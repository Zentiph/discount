//! Scans the message history of guilds.
//!
//! A scan runs whenever the bot connects, and continues where the last one
//! stopped. That way it also gets the messages sent while the bot was offline.

pub mod channel;
pub mod discord;
pub mod intervals;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use chrono::Utc;
use serenity::all::{Context, Guild, GuildId};
use sqlx::SqlitePool;
use tokio::{sync::Semaphore, task::JoinHandle};
use tracing::{debug, error, info, warn};

use crate::{
    AppState,
    bot::convert,
    config::guild_config::GuildConfig,
    db::{
        messages::{OnDuplicate, StoreCounts},
        names::{save_member, users_to_check},
        scan_state::begin_scan,
        writer::WriteOp,
    },
    scan::{
        channel::{ScanError, ScanSettings, scan_channel},
        discord::DiscordHistory,
        intervals::Intervals,
    },
};

/// How many channels to scan at once, over all guilds.
const MAX_CHANNELS: usize = 3;

/// The scans of a guild.
#[derive(Default, Debug)]
struct GuildScans {
    /// Held while scanning, so that only one runs at a time. Contains whether
    /// a scan has already started since the bot did.
    lock: Arc<tokio::sync::Mutex<bool>>,
    tasks: Vec<JoinHandle<()>>,
}
impl GuildScans {
    /// Stop every scan. What's already stored is kept.
    async fn stop(self) {
        for task in &self.tasks {
            task.abort();
        }
        for task in self.tasks {
            // being stopped counts as an error too
            if let Err(e) = task.await
                && e.is_panic()
            {
                error!("A scan crashed: {e}");
            }
        }
    }
}

/// Runs scans in the background.
#[derive(Debug)]
pub struct Scanner {
    /// `None` once stopped for good.
    guilds: Mutex<Option<HashMap<GuildId, GuildScans>>>,
    permits: Arc<Semaphore>,
}
impl Default for Scanner {
    fn default() -> Self {
        Self {
            guilds: Mutex::new(Some(HashMap::new())),
            permits: Arc::new(Semaphore::new(MAX_CHANNELS)),
        }
    }
}
impl Scanner {
    /// Scan a guild in the background, after any scan of it that's running.
    ///
    /// # Arguments
    ///
    /// - `state` (`Arc<AppState>`) - The global app state.
    /// - `ctx` (`Context`) - The context to make requests with.
    /// - `guild` (`Guild`) - The guild.
    pub fn start(&self, state: Arc<AppState>, ctx: Context, guild: Guild) {
        let mut guilds = self.lock_guilds();
        let Some(guilds) = guilds.as_mut() else {
            return; // shutting down
        };
        let scans = guilds.entry(guild.id).or_default();
        scans.tasks.retain(|task| !task.is_finished());

        let lock = Arc::clone(&scans.lock);
        let permits = Arc::clone(&self.permits);
        scans.tasks.push(tokio::spawn(async move {
            let mut has_started = lock.lock().await;
            let is_first = !std::mem::replace(&mut *has_started, true);
            let config = state.global_config.guild_config(guild.id);
            let result =
                scan_guild(&state, &ctx, &guild, config, &permits, is_first);
            if let Err(e) = result.await {
                error!("Failed to scan guild '{}': {e}", guild.name);
            }
        }));
    }

    /// Stop scanning a guild.
    ///
    /// # Arguments
    ///
    /// - `guild` (`GuildId`) - The guild.
    pub async fn stop(&self, guild: GuildId) {
        let scans = self
            .lock_guilds()
            .as_mut()
            .and_then(|guilds| guilds.remove(&guild));
        if let Some(scans) = scans {
            scans.stop().await;
        }
    }

    /// Stop every scan, and don't start new ones.
    pub async fn stop_all(&self) {
        let guilds = self.lock_guilds().take().unwrap_or_default();
        for scans in guilds.into_values() {
            scans.stop().await;
        }
    }

    /// Lock the map of guilds.
    fn lock_guilds(
        &self,
    ) -> MutexGuard<'_, Option<HashMap<GuildId, GuildScans>>> {
        // the map is never left half-changed, so it's fine after a panic
        self.guilds.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Scan every channel of a guild.
async fn scan_guild(
    state: &AppState,
    ctx: &Context,
    guild: &Guild,
    config: &GuildConfig,
    permits: &Semaphore,
    is_first: bool,
) -> Result<(), ScanError> {
    let name = &guild.name;
    let now = Utc::now();
    let pool = state.db_manager.get(guild.id).await?;
    let fingerprint = config.scan_fingerprint().map_err(ScanError::Config)?;
    // reconnecting shouldn't refresh everything again
    let refresh = is_first && config.update_on_rescan;
    let progress = begin_scan(&pool, &fingerprint, refresh).await?;

    let settings = ScanSettings {
        pool,
        config,
        intervals: Intervals::new(config, now).map_err(ScanError::Config)?,
        on_duplicate: OnDuplicate::for_rescan(config),
        now,
    };
    let bot = ctx.cache.current_user().id;
    let history = DiscordHistory::new(Arc::clone(&ctx.http), guild.id);
    let found = history
        .find_targets(guild, bot, config, &settings.intervals)
        .await?;
    if !found.threads.is_empty() {
        let op = WriteOp::Channels(found.threads);
        state.writers.send(guild.id, op).await;
    }
    let (targets, mut skipped) = (found.targets, found.skipped);
    info!(
        "Scanning {} channels and threads in '{name}'",
        targets.len()
    );

    let scans = targets.iter().map(|target| {
        let (history, settings, progress) = (&history, &settings, &progress);
        async move {
            let _permit = permits.acquire().await;
            let through = progress.get(&target.id).copied();
            let result = scan_channel(history, settings, target, through).await;
            if let Ok(counts) = &result {
                debug!("Scanned '{}' in '{name}': {counts:?}", target.name);
            }
            (target, result)
        }
    });
    let mut total = StoreCounts::default();
    for (target, result) in futures::future::join_all(scans).await {
        match result {
            Ok(counts) => total += counts,
            Err(e) => skipped.push(format!("#{} ({e})", target.name)),
        }
    }

    if let Err(e) = update_members(&history, &settings.pool, refresh).await {
        warn!("Could not look up every member of '{name}': {e}");
    }

    info!(
        "Finished scanning '{name}': {} new messages, {} updated",
        total.inserted, total.updated
    );
    if !skipped.is_empty() {
        warn!(
            "Could not fully scan {} channels in '{name}': {}",
            skipped.len(),
            skipped.join(", ")
        );
    }
    Ok(())
}

/// Look up the nicknames and join dates of stored users, which messages from
/// history don't come with.
async fn update_members(
    history: &DiscordHistory,
    pool: &SqlitePool,
    all: bool,
) -> Result<(), ScanError> {
    for user in users_to_check(pool, all).await? {
        let member = history.member(user).await?;
        let row = member.as_ref().map(convert::member_row);
        save_member(pool, user, row.as_ref()).await?;
    }
    Ok(())
}
