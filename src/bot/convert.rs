//! Converts Discord data to what's needed to decide whether to log a message.

use std::collections::HashMap;

use serenity::all::{
    ChannelId, ChannelType, GuildChannel, Member, Message, MessageType,
    PartialMember, User,
};

use crate::{
    db::names::{MemberRow, UserRow},
    filters::{AuthorKind, ChannelKind, Location, MessageInfo},
};

/// Discord's number for media channels, which serenity has no name for. They
/// work like forums.
const MEDIA_CHANNEL: u8 = 16;

/// Get the location of a channel or thread.
///
/// # Arguments
///
/// - `channel` (`&GuildChannel`) - The channel or thread.
/// - `channels` (`&HashMap<ChannelId, GuildChannel>`) - The guild's channels, to find a thread's parent in.
///
/// # Returns
///
/// - `Option<Location>` - The location, or `None` if messages can't be sent there or a thread's parent is unknown.
pub fn location(
    channel: &GuildChannel,
    channels: &HashMap<ChannelId, GuildChannel>,
) -> Option<Location> {
    let is_thread = matches!(
        channel.kind,
        ChannelType::PublicThread
            | ChannelType::PrivateThread
            | ChannelType::NewsThread
    );
    let parent = if is_thread {
        channels.get(&channel.parent_id?)?
    } else {
        channel
    };
    let kind = match parent.kind {
        ChannelType::Text => ChannelKind::Text,
        ChannelType::News => ChannelKind::Announcement,
        ChannelType::Voice => ChannelKind::Voice,
        ChannelType::Stage => ChannelKind::Stage,
        ChannelType::Forum | ChannelType::Unknown(MEDIA_CHANNEL) => {
            ChannelKind::Forum
        }
        _ => return None,
    };
    Some(Location {
        channel: parent.id,
        kind,
        nsfw: parent.nsfw,
        category: parent.parent_id,
        thread: is_thread.then_some(channel.id),
    })
}

/// Get the parts of a message needed to decide whether to log it.
///
/// # Arguments
///
/// - `message` (`&Message`) - The message. Its author's roles are only known if it came from the gateway.
/// - `location` (`Location`) - Where it was sent.
///
/// # Returns
///
/// - `MessageInfo` - The parts of the message.
pub fn message_info(message: &Message, location: Location) -> MessageInfo {
    MessageInfo {
        author: message.author.id,
        author_kind: author_kind(message),
        author_roles: message
            .member
            .as_ref()
            .map(|member| member.roles.clone())
            .unwrap_or_default(),
        location,
        timestamp: message.timestamp,
        is_system: !matches!(
            message.kind,
            MessageType::Regular
                | MessageType::InlineReply
                | MessageType::ChatInputCommand
                | MessageType::ContextMenuCommand
        ),
        content: message.content.clone(),
        has_attachments: !message.attachments.is_empty(),
        has_stickers: !message.sticker_items.is_empty(),
    }
}

/// Get the row to store for a user.
///
/// # Arguments
///
/// - `user` (`&User`) - The user.
/// - `member` (`Option<MemberRow>`) - How they appear in the guild, if known.
///
/// # Returns
///
/// - `UserRow` - The row.
pub fn user_row(user: &User, member: Option<MemberRow>) -> UserRow {
    UserRow {
        id: user.id,
        username: user.name.clone(),
        global_name: user.global_name.clone(),
        is_bot: user.bot,
        avatar: user.avatar.map(|hash| hash.to_string()),
        member,
    }
}

/// Get how a member appears in their guild.
///
/// # Arguments
///
/// - `member` (`&Member`) - The member.
///
/// # Returns
///
/// - `MemberRow` - How they appear.
pub fn member_row(member: &Member) -> MemberRow {
    MemberRow {
        nickname: member.nick.clone(),
        avatar: member.avatar.map(|hash| hash.to_string()),
        joined_at: member.joined_at.map(|time| *time),
    }
}

/// Get how a member that came with a message appears in their guild.
///
/// # Arguments
///
/// - `member` (`&PartialMember`) - The member.
///
/// # Returns
///
/// - `MemberRow` - How they appear.
pub fn partial_member_row(member: &PartialMember) -> MemberRow {
    MemberRow {
        nickname: member.nick.clone(),
        avatar: member.avatar.map(|hash| hash.to_string()),
        joined_at: member.joined_at.map(|time| *time),
    }
}

/// Get what kind of author sent a message.
///
/// # Arguments
///
/// - `message` (`&Message`) - The message.
///
/// # Returns
///
/// - `AuthorKind` - The kind of author.
pub fn author_kind(message: &Message) -> AuthorKind {
    // bots reply to commands through a webhook with their application's ID
    let is_command_reply = message
        .application_id
        .zip(message.webhook_id)
        .is_some_and(|(app, webhook)| app.get() == webhook.get());

    if message.webhook_id.is_some() && !is_command_reply {
        AuthorKind::Webhook
    } else if message.author.bot {
        AuthorKind::Bot
    } else {
        AuthorKind::User
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use serenity::all::RoleId;

    use super::*;

    fn channel(id: u64, kind: u8, parent: Option<u64>) -> GuildChannel {
        serde_json::from_value(json!({
            "id": id.to_string(),
            "guild_id": "1",
            "type": kind,
            "name": "test",
            "parent_id": parent.map(|id| id.to_string()),
            "nsfw": id == 11,
        }))
        .unwrap()
    }

    fn message(extra: Value) -> Message {
        let mut value = json!({
            "id": "100",
            "channel_id": "10",
            "author": {
                "id": "3",
                "username": "someone",
                "discriminator": "0",
                "avatar": null,
            },
            "content": "hello",
            "timestamp": "2026-01-01T00:00:00.123000+00:00",
            "edited_timestamp": null,
            "tts": false,
            "mention_everyone": false,
            "mentions": [],
            "mention_roles": [],
            "attachments": [],
            "embeds": [],
            "pinned": false,
            "type": 0,
        });
        value
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn locations() {
        let channels: HashMap<_, _> = [
            channel(10, 0, Some(5)),
            channel(11, 15, None),
            channel(5, 4, None),
        ]
        .map(|c| (c.id, c))
        .into();
        let get = |channel: GuildChannel| location(&channel, &channels);

        let text = Location {
            channel: ChannelId::new(10),
            kind: ChannelKind::Text,
            nsfw: false,
            category: Some(ChannelId::new(5)),
            thread: None,
        };
        assert_eq!(get(channel(10, 0, Some(5))), Some(text.clone()));

        // threads use everything from their parent
        let thread = Location {
            thread: Some(ChannelId::new(20)),
            ..text
        };
        for kind in [10, 11, 12] {
            assert_eq!(get(channel(20, kind, Some(10))), Some(thread.clone()));
        }
        let post = get(channel(21, 11, Some(11))).unwrap();
        assert_eq!(post.kind, ChannelKind::Forum);
        assert!(post.nsfw);

        for (kind, expected) in [
            (2, Some(ChannelKind::Voice)),
            (5, Some(ChannelKind::Announcement)),
            (13, Some(ChannelKind::Stage)),
            (15, Some(ChannelKind::Forum)),
            (16, Some(ChannelKind::Forum)),
            (4, None),
            (99, None),
        ] {
            let kind_of = get(channel(30, kind, None)).map(|l| l.kind);
            assert_eq!(kind_of, expected, "{kind}");
        }
        // unknown parent
        assert_eq!(get(channel(22, 11, Some(999))), None);
    }

    #[test]
    fn author_kinds() {
        let bot = json!({
            "id": "3",
            "username": "bot",
            "discriminator": "0",
            "avatar": null,
            "bot": true,
        });
        for (extra, expected) in [
            (json!({}), AuthorKind::User),
            (json!({"author": bot}), AuthorKind::Bot),
            (
                json!({"author": bot, "webhook_id": "7"}),
                AuthorKind::Webhook,
            ),
            (
                json!({"author": bot, "webhook_id": "7", "application_id": "8"}),
                AuthorKind::Webhook,
            ),
            (
                json!({"author": bot, "webhook_id": "8", "application_id": "8"}),
                AuthorKind::Bot,
            ),
        ] {
            assert_eq!(
                author_kind(&message(extra.clone())),
                expected,
                "{extra}"
            );
        }
    }

    #[test]
    fn message_details() {
        let place = location(&channel(10, 0, None), &HashMap::new()).unwrap();
        let info = |extra| message_info(&message(extra), place.clone());

        let plain = info(json!({}));
        assert!(!plain.is_system && !plain.has_attachments);
        assert!(!plain.has_stickers && plain.author_roles.is_empty());
        assert_eq!(plain.content, "hello");

        // reply, slash command, context menu command
        for kind in [19, 20, 23] {
            assert!(!info(json!({"type": kind})).is_system, "{kind}");
        }
        // pin, join, boost, not known yet
        for kind in [6, 7, 8, 200] {
            assert!(info(json!({"type": kind})).is_system, "{kind}");
        }

        let full = info(json!({
            "member": {"roles": ["4"], "deaf": false, "mute": false},
            "sticker_items": [{"id": "1", "name": "s", "format_type": 1}],
        }));
        assert_eq!(full.author_roles, [RoleId::new(4)]);
        assert!(full.has_stickers);
    }
}
