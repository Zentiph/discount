//! Direct Discord API interactions, like events and commands.

use std::sync::atomic::{AtomicBool, Ordering};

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
/// - `setup_done` (`AtomicBool`) - Whether the bot's startup has been run.
pub struct Bot {
    pub state: AppState,
    setup_done: AtomicBool,
}

impl Bot {
    /// Initialize a bot with a global app state.
    ///
    /// # Arguments
    ///
    /// - `state` (`AppState`) - The app state.
    ///
    /// # Returns
    ///
    /// - `Self` - The initialized bot.
    pub fn new(state: AppState) -> Self {
        Self {
            state,
            setup_done: AtomicBool::new(false),
        }
    }
}

#[async_trait]
impl EventHandler for Bot {
    async fn ready(&self, ctx: Context, ready: Ready) {
        info!("Connected as {}", ready.user.name);

        // this block only executes the first time ready() is called
        if !self.setup_done.swap(true, Ordering::Relaxed) {
            match (Command::set_global_commands(
                &ctx.http,
                vec![/* TODO: add commands */],
            ))
            .await
            {
                Ok(cmds) => info!("Registered {} commands", cmds.len()),
                Err(e) => {
                    error!("Failed to register commands: {e}");
                }
            }

            ctx.set_activity(Some(ActivityData::listening("your messages")));
        }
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
