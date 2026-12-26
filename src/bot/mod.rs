//! Direct Discord API interactions, like events and commands.

use std::sync::Arc;

use serenity::{
    all::{ActivityData, Context, EventHandler, Ready},
    async_trait,
};
use tracing::info;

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
    }

    // async fn message(&self, _ctx: Context, msg: Message) {
    //     if let Err(e) = scraper::ingest(&self.state, &msg).await {
    //         error!("Failed to ingest message {}: {e:#}", msg.id)
    //     }
    // }

    // TODO: eventually add commands such as /find, /top {metric}, etc. using the collected data
}
