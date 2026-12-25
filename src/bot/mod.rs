//! Direct Discord API interactions, like events and commands.

use serenity::{
    all::{ActivityData, Command, Context, EventHandler, Interaction, Ready},
    async_trait,
};
use tracing::{error, info, warn};

use crate::AppState;

/// The bot's core.
///
/// # Fields
///
/// - `state` (`AppState`) - The global app state.
pub struct Bot {
    pub state: AppState,
}

#[async_trait]
impl EventHandler for Bot {
    async fn ready(&self, ctx: Context, ready: Ready) {
        match (Command::set_global_commands(
            &ctx.http,
            vec![/* TODO: add commands */],
        ))
        .await
        {
            Ok(cmds) => info!("Registered {} commands", cmds.len()),
            Err(e) => {
                error!("Failed to register commands: {e}");
                return;
            }
        }

        ctx.set_activity(Some(ActivityData::listening("your messages")));

        info!(
            "Logged in as {} and commands have been synced",
            ready.user.name
        );
    }

    async fn interaction_create(
        &self,
        _ctx: Context,
        interaction: Interaction,
    ) {
        if let Interaction::Command(_cmd) = interaction {
            // TODO: command handling
        } else {
            warn!(
                "Received invalid interaction: {:?} ({})",
                interaction.kind(),
                interaction.id()
            );
        }
    }

    // TODO: eventually add commands such as /find, /top {metric}, etc. using the collected data
}
