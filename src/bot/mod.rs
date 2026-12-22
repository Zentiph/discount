//! Module for most of the direct Discord API interactions, like events and commands.

use serenity::{
    all::{ActivityData, Command, Context, EventHandler, Interaction, Ready},
    async_trait,
};
use tracing::{error, info, warn};

/// The bot's core.
pub struct Bot;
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

        // TODO: debug handler like FizzBuzz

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
            warn!("Received invalid interaction: {interaction:?}");
        }
    }
}
