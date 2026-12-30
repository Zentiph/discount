//! Direct Discord API interactions, like events and commands.

use std::sync::Arc;

use serenity::{
    all::{
        ActivityData, Context, EventHandler, Guild, Ready, UnavailableGuild,
    },
    async_trait,
};
use tracing::{debug, error, info, warn};

use crate::AppState;

/// The bot's core.
///
/// # Fields
///
/// - `state` (`Arc<AppState>`) - The global app state.
pub struct Bot {
    pub state: Arc<AppState>,
}
#[async_trait]
impl EventHandler for Bot {
    async fn ready(&self, ctx: Context, ready: Ready) {
        ctx.set_activity(Some(ActivityData::listening("your messages")));
        info!("Connected as {}", ready.user.name);

        // likely a mistyped ID, which would leave the guild on the defaults
        for id in self.state.global_config.guilds.keys() {
            if !ready.guilds.iter().any(|guild| guild.id == *id) {
                warn!("[guilds.{id}] is configured, but the bot isn't in it");
            }
        }
    }

    // sent for every guild after connecting, and when joining a new one
    async fn guild_create(
        &self,
        _ctx: Context,
        guild: Guild,
        _is_new: Option<bool>,
    ) {
        let (id, name) = (guild.id, &guild.name);
        if !self.state.global_config.guild_config(id).enabled {
            debug!("Skipping guild '{name}' ({id}), since it's disabled");
            return;
        }
        match self.state.db_manager.get(id).await {
            Ok(_) => info!("Opened database of guild '{name}' ({id})"),
            Err(e) => {
                error!("Failed to open database of guild '{name}' ({id}): {e}");
            }
        }
    }

    async fn guild_delete(
        &self,
        _ctx: Context,
        incomplete: UnavailableGuild,
        _full: Option<Guild>,
    ) {
        // an unavailable guild is only having an outage
        if !incomplete.unavailable {
            let id = incomplete.id;
            self.state.db_manager.close(id).await;
            info!("Left guild {id}, its database is kept");
        }
    }

    // async fn message(&self, _ctx: Context, msg: Message) {
    //     if let Err(e) = scraper::ingest(&self.state, &msg).await {
    //         error!("Failed to ingest message {}: {e:#}", msg.id)
    //     }
    // }

    // TODO: eventually add commands such as /find, /top {metric}, etc. using the collected data
}
