//! Direct Discord API interactions, like events and commands.

pub mod commands;
pub mod convert;

use std::sync::Arc;

use chrono::Utc;
use serenity::{
    all::{
        ActivityData, ChannelId, Context, EventHandler, Guild, GuildChannel,
        GuildId, Interaction, Message, MessageId, MessageUpdateEvent,
        PartialGuild, Reaction, Ready, UnavailableGuild,
    },
    async_trait,
};
use tracing::{debug, error, info, warn};

use crate::{
    AppState,
    config::guild_config::GuildConfig,
    db::{messages::MessageFields, writer::WriteOp},
    extract::{emoji_key, extract, extract_edit},
    filters::{Location, should_log},
    structure::{changed_rows, channel_row},
};

/// The bot's core.
///
/// # Fields
///
/// - `state` (`Arc<AppState>`) - The global app state.
pub struct Bot {
    pub state: Arc<AppState>,
}
impl Bot {
    /// Get a guild's config, unless logging is disabled for it.
    fn enabled_config(&self, guild: GuildId) -> Option<&GuildConfig> {
        let config = self.state.global_config.guild_config(guild);
        config.enabled.then_some(config)
    }

    /// Find where a channel or thread is in its guild.
    async fn locate(
        &self,
        ctx: &Context,
        guild: GuildId,
        channel: ChannelId,
    ) -> Option<Location> {
        let cached = ctx.cache.guild(guild).and_then(|guild| {
            let channel = guild.channels.get(&channel).or_else(|| {
                guild.threads.iter().find(|thread| thread.id == channel)
            })?;
            convert::location(channel, &guild.channels)
        });
        if cached.is_some() {
            return cached;
        }

        // not every thread is cached
        let channel = ctx.http.get_channel(channel).await.ok()?.guild()?;
        let guild = ctx.cache.guild(guild)?;
        convert::location(&channel, &guild.channels)
    }

    /// Mark messages as deleted, if the guild wants that.
    async fn delete(&self, guild: Option<GuildId>, ids: Vec<MessageId>) {
        if let Some(guild) = guild
            && let Some(config) = self.enabled_config(guild)
            && config.fields.include_deleted
        {
            let op = WriteOp::Delete {
                ids,
                at: Utc::now(),
            };
            self.state.writers.send(guild, op).await;
        }
    }

    /// Make a change to reactions, if the guild collects them.
    async fn change_reactions(&self, guild: Option<GuildId>, op: WriteOp) {
        if let Some(guild) = guild
            && let Some(config) = self.enabled_config(guild)
            && config.fields.include_reactions
        {
            self.state.writers.send(guild, op).await;
        }
    }

    /// Store the current name and place of a channel or thread.
    async fn update_channel(&self, ctx: &Context, channel: &GuildChannel) {
        let id = channel.guild_id;
        let Some(config) = self.enabled_config(id) else {
            return;
        };
        let rows = ctx
            .cache
            .guild(id)
            .map(|guild| changed_rows(channel, &guild.channels, config))
            .unwrap_or_default();
        if !rows.is_empty() {
            self.state.writers.send(id, WriteOp::Channels(rows)).await;
        }
    }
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
        ctx: Context,
        guild: Guild,
        _is_new: Option<bool>,
    ) {
        let (id, name) = (guild.id, &guild.name);
        let Some(config) = self.enabled_config(id) else {
            debug!("Skipping guild '{name}' ({id}), since it's disabled");
            return;
        };
        if self.state.wrapped.is_some()
            && let Err(e) =
                id.create_command(&ctx, commands::wrapped_command()).await
        {
            warn!("Failed to add /wrapped to guild '{name}' ({id}): {e}");
        }
        match self.state.db_manager.get(id).await {
            Ok(_) => {
                info!("Opened database of guild '{name}' ({id})");
                let op = WriteOp::Guild {
                    name: name.clone(),
                    icon: guild.icon.map(|hash| hash.to_string()),
                };
                self.state.writers.send(id, op).await;
                let rows = guild
                    .channels
                    .values()
                    .chain(&guild.threads)
                    .filter_map(|c| channel_row(c, &guild.channels, config))
                    .collect();
                self.state.writers.send(id, WriteOp::Channels(rows)).await;

                let state = Arc::clone(&self.state);
                self.state.scanner.start(state, ctx, guild);
            }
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
            self.state.scanner.stop(id).await;
            self.state.writers.close(id).await;
            self.state.db_manager.close(id).await;
            info!("Left guild {id}, its database is kept");
        }
    }

    async fn guild_update(
        &self,
        _ctx: Context,
        _old: Option<Guild>,
        guild: PartialGuild,
    ) {
        if self.enabled_config(guild.id).is_some() {
            let op = WriteOp::Guild {
                name: guild.name,
                icon: guild.icon.map(|hash| hash.to_string()),
            };
            self.state.writers.send(guild.id, op).await;
        }
    }

    // deleted channels stay stored, since their messages do too
    async fn channel_create(&self, ctx: Context, channel: GuildChannel) {
        self.update_channel(&ctx, &channel).await;
    }

    async fn channel_update(
        &self,
        ctx: Context,
        _old: Option<GuildChannel>,
        channel: GuildChannel,
    ) {
        self.update_channel(&ctx, &channel).await;
    }

    async fn thread_create(&self, ctx: Context, thread: GuildChannel) {
        self.update_channel(&ctx, &thread).await;
    }

    async fn thread_update(
        &self,
        ctx: Context,
        _old: Option<GuildChannel>,
        thread: GuildChannel,
    ) {
        self.update_channel(&ctx, &thread).await;
    }

    async fn message(&self, ctx: Context, message: Message) {
        let Some(guild) = message.guild_id else {
            return; // a DM
        };
        let Some(config) = self.enabled_config(guild) else {
            return;
        };
        let (id, channel) = (message.id, message.channel_id);
        let Some(location) = self.locate(&ctx, guild, channel).await else {
            // without it, there's no way to know if logging this is allowed
            warn!("Skipped message {id}, since channel {channel} is unknown");
            return;
        };

        let info = convert::message_info(&message, location);
        match should_log(&info, config, Utc::now()) {
            Ok(true) => {
                let row = extract(&message, &info.location, config);
                let op = WriteOp::Insert(Box::new(row));
                self.state.writers.send(guild, op).await;
            }
            Ok(false) => {}
            Err(e) => error!("Skipped message {id} in guild {guild}: {e}"),
        }
    }

    async fn message_update(
        &self,
        _ctx: Context,
        _old: Option<Message>,
        _new: Option<Message>,
        event: MessageUpdateEvent,
    ) {
        if let Some(guild) = event.guild_id
            && let Some(config) = self.enabled_config(guild)
        {
            let fields = extract_edit(&event, config);
            if fields != MessageFields::default() {
                let op = WriteOp::Edit {
                    id: event.id,
                    fields: Box::new(fields),
                };
                self.state.writers.send(guild, op).await;
            }
        }
    }

    async fn message_delete(
        &self,
        _ctx: Context,
        _channel: ChannelId,
        id: MessageId,
        guild: Option<GuildId>,
    ) {
        self.delete(guild, vec![id]).await;
    }

    async fn message_delete_bulk(
        &self,
        _ctx: Context,
        _channel: ChannelId,
        ids: Vec<MessageId>,
        guild: Option<GuildId>,
    ) {
        self.delete(guild, ids).await;
    }

    async fn reaction_add(&self, _ctx: Context, reaction: Reaction) {
        let (emoji, name) = emoji_key(&reaction.emoji);
        let id = reaction.message_id;
        let user = reaction
            .guild_id
            .and_then(|guild| self.enabled_config(guild))
            .filter(|config| config.fields.include_reactors)
            .zip(reaction.member.as_ref())
            .filter(|(config, member)| !config.blocks_user(member.user.id))
            .map(|(_, member)| {
                let row = convert::member_row(member);
                Box::new(convert::user_row(&member.user, Some(row)))
            });
        let op = WriteOp::AddReaction {
            id,
            emoji,
            name,
            user,
        };
        self.change_reactions(reaction.guild_id, op).await;
    }

    async fn reaction_remove(&self, _ctx: Context, reaction: Reaction) {
        let (emoji, _) = emoji_key(&reaction.emoji);
        let id = reaction.message_id;
        let user = reaction.user_id;
        let op = WriteOp::RemoveReaction { id, emoji, user };
        self.change_reactions(reaction.guild_id, op).await;
    }

    async fn reaction_remove_all(
        &self,
        ctx: Context,
        channel: ChannelId,
        id: MessageId,
    ) {
        // this event doesn't come with its guild
        let guild = ctx.cache.guilds().into_iter().find(|&guild| {
            ctx.cache.guild(guild).is_some_and(|guild| {
                guild.channels.contains_key(&channel)
                    || guild.threads.iter().any(|t| t.id == channel)
            })
        });
        let op = WriteOp::ClearReactions { id, emoji: None };
        self.change_reactions(guild, op).await;
    }

    async fn reaction_remove_emoji(&self, _ctx: Context, reaction: Reaction) {
        let (emoji, _) = emoji_key(&reaction.emoji);
        let op = WriteOp::ClearReactions {
            id: reaction.message_id,
            emoji: Some(emoji),
        };
        self.change_reactions(reaction.guild_id, op).await;
    }

    async fn interaction_create(&self, ctx: Context, interaction: Interaction) {
        if let Interaction::Command(command) = interaction
            && command.data.name == commands::WRAPPED
        {
            let response =
                commands::wrapped_response(&self.state, &command).await;
            if let Err(e) = command.create_response(&ctx, response).await {
                error!("Failed to respond to /wrapped: {e}");
            }
        }
    }

    // TODO: eventually add commands such as /find, /top {metric}, etc. using the collected data
}
