//! The bot's slash commands.

use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;
use serenity::all::{
    CommandInteraction, CommandOptionType, CreateCommand, CreateCommandOption,
    CreateInteractionResponse, CreateInteractionResponseMessage, GuildId,
    ResolvedValue, UserId,
};
use tracing::error;

use crate::{AppState, db::messages::has_messages};

/// The name of the command that gives users a link to their wrapped.
pub const WRAPPED: &str = "wrapped";

/// The year Discord launched.
const FIRST_YEAR: i32 = 2015;

/// Get the definition of `/wrapped`.
///
/// # Returns
///
/// - `CreateCommand` - The command.
pub fn wrapped_command() -> CreateCommand {
    CreateCommand::new(WRAPPED)
        .description("Get your private link to your wrapped")
        .add_option(CreateCommandOption::new(
            CommandOptionType::Integer,
            "year",
            "The year to look back on (the latest one if left out)",
        ))
}

/// Answer a use of `/wrapped`.
///
/// # Arguments
///
/// - `state` (`&AppState`) - The global app state.
/// - `command` (`&CommandInteraction`) - The use of the command.
///
/// # Returns
///
/// - `CreateInteractionResponse` - The response, which only the user can see.
pub async fn wrapped_response(
    state: &AppState,
    command: &CommandInteraction,
) -> CreateInteractionResponse {
    let year = command.data.options().iter().find_map(|option| {
        match (option.name, &option.value) {
            ("year", ResolvedValue::Integer(year)) => Some(*year),
            _ => None,
        }
    });
    let text = match command.guild_id {
        Some(guild) => {
            wrapped_text(state, guild, command.user.id, year, Utc::now()).await
        }
        None => "Use this in a server.".into(),
    };
    CreateInteractionResponse::Message(
        CreateInteractionResponseMessage::new()
            .content(text)
            .ephemeral(true),
    )
}

/// Get what to answer to a use of `/wrapped`.
async fn wrapped_text(
    state: &AppState,
    guild: GuildId,
    user: UserId,
    year: Option<i64>,
    now: DateTime<Utc>,
) -> String {
    let config = state.global_config.guild_config(guild);
    let Some(links) = state.wrapped.as_ref().filter(|_| config.enabled) else {
        return "Wrapped isn't set up for this server.".into();
    };
    if config.blocks_user(user) {
        return "Your messages aren't logged, so you don't have a wrapped."
            .into();
    }

    let this_year = now.with_timezone(&config.timezone).year();
    let year = match year {
        None => latest_year(now, config.timezone),
        Some(year) => match i32::try_from(year) {
            Ok(year) if (FIRST_YEAR..=this_year).contains(&year) => year,
            _ => {
                return format!(
                    "Pick a year from {FIRST_YEAR} to {this_year}."
                );
            }
        },
    };

    let start = year_start(year, config.timezone);
    let end = year_start(year + 1, config.timezone);
    let result = match state.db_manager.get(guild).await {
        Ok(pool) => has_messages(&pool, user, start, end).await,
        Err(e) => Err(e),
    };
    match result {
        Ok(true) => format!(
            "Here's your {year} wrapped: <{}>\n\
            Anyone with this link can see it, so only share it if you're fine \
            with that. If it doesn't open, it may not be published yet.",
            links.link(guild, year, user)
        ),
        Ok(false) => {
            format!("I don't have any messages from you in {year}.")
        }
        Err(e) => {
            error!("Failed to look up messages in guild {guild}: {e}");
            "Something went wrong. Try again later.".into()
        }
    }
}

/// Get the year people want to look back on: this one once it's December,
/// otherwise the last.
fn latest_year(now: DateTime<Utc>, timezone: Tz) -> i32 {
    let now = now.with_timezone(&timezone);
    if now.month() == 12 {
        now.year()
    } else {
        now.year() - 1
    }
}

/// Get when a year starts in a timezone.
fn year_start(year: i32, timezone: Tz) -> DateTime<Utc> {
    let midnight = NaiveDate::from_ymd_opt(year, 1, 1)
        .unwrap_or_default()
        .and_time(chrono::NaiveTime::MIN);
    timezone
        .from_local_datetime(&midnight)
        .earliest()
        .map_or_else(|| midnight.and_utc(), |start| start.to_utc())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tempfile::{TempDir, tempdir};

    use super::*;
    use crate::{
        db::{manager::DbManager, writer::GuildWriters},
        scan::Scanner,
        wrapped::WrappedLinks,
    };

    const GUILD: GuildId = GuildId::new(1);
    const NOW: &str = "2027-01-05T00:00:00Z";

    /// A state where user 3 sent a message right as 2026 started in New York.
    async fn setup(config: &str, with_site: bool) -> (TempDir, AppState) {
        let dir = tempdir().unwrap();
        let db_manager = Arc::new(DbManager::new(dir.path()));
        sqlx::query(
            "INSERT INTO messages
                (id, channel_id, author_id, created_at, kind, is_bot, is_webhook)
            VALUES (1, 1, 3, ?, 0, 0, 0)",
        )
        .bind(time("2026-01-01T05:00:00Z").timestamp_millis())
        .execute(&db_manager.get(GUILD).await.unwrap())
        .await
        .unwrap();
        let links = WrappedLinks::new(
            "https://example.com",
            "0123456789abcdef0123456789abcdef".into(),
        );
        let state = AppState {
            global_config: format!(
                "[default_guild_config]\ntimezone = \"America/New_York\"\n{config}"
            )
            .parse()
            .unwrap(),
            writers: GuildWriters::new(Arc::clone(&db_manager)),
            db_manager,
            scanner: Scanner::default(),
            wrapped: links.ok().filter(|_| with_site),
        };
        (dir, state)
    }

    fn time(time: &str) -> DateTime<Utc> {
        time.parse().unwrap()
    }

    #[tokio::test]
    async fn link_is_given_for_years_with_messages() {
        let (_dir, state) = setup("", true).await;
        for (user, year, expected) in [
            (3, None, "https://example.com/2026#"),
            (3, Some(2026), "https://example.com/2026#"),
            (3, Some(2025), "any messages from you in 2025"),
            (4, None, "any messages from you in 2026"),
            (3, Some(2014), "Pick a year from 2015 to 2027"),
            (3, Some(2028), "Pick a year"),
            (3, Some(i64::MAX), "Pick a year"),
        ] {
            let user = UserId::new(user);
            let text = wrapped_text(&state, GUILD, user, year, time(NOW)).await;
            assert!(text.contains(expected), "{year:?}: {text}");
        }
        state.db_manager.close_all().await;
    }

    #[tokio::test]
    async fn no_link_when_unavailable() {
        for (config, with_site, expected) in [
            ("", false, "isn't set up"),
            ("enabled = false", true, "isn't set up"),
            (
                "[default_guild_config.blacklist]\nusers = [3]",
                true,
                "aren't logged",
            ),
        ] {
            let (_dir, state) = setup(config, with_site).await;
            let user = UserId::new(3);
            let text = wrapped_text(&state, GUILD, user, None, time(NOW)).await;
            assert!(text.contains(expected), "{text}");
            state.db_manager.close_all().await;
        }
    }

    #[test]
    fn latest_year_changes_in_december() {
        let new_york = chrono_tz::America::New_York;
        for (now, expected) in [
            ("2026-11-30T12:00:00Z", 2025),
            ("2026-12-01T04:59:59Z", 2025),
            ("2026-12-01T05:00:00Z", 2026),
            ("2027-01-01T04:59:59Z", 2026),
            ("2027-01-01T05:00:00Z", 2026),
        ] {
            assert_eq!(latest_year(time(now), new_york), expected, "{now}");
        }
    }
}
