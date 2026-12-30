//! Turns Discord messages into database rows.
//!
//! Fields that a guild doesn't collect are left as `None`.

use std::collections::BTreeMap;

use serenity::all::{
    Attachment, Message, MessageType, MessageUpdateEvent, ReactionType, User,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::{
    bot::convert,
    config::guild_config::{FieldConfig, GuildConfig},
    db::{
        messages::{
            AttachmentRow, EmojiCount, MessageFields, MessageRow, StickerRow,
        },
        names::UserRow,
    },
    filters::{AuthorKind, ChannelKind, Location},
};

/// Build the row to store for a message.
///
/// Messages don't come with who reacted to them, so if that's collected,
/// `reactors` is left empty to be filled in.
///
/// # Arguments
///
/// - `message` (`&Message`) - The message.
/// - `location` (`&Location`) - Where it was sent.
/// - `guild_config` (`&GuildConfig`) - The guild's config.
///
/// # Returns
///
/// - `MessageRow` - The row.
pub fn extract(
    message: &Message,
    location: &Location,
    guild_config: &GuildConfig,
) -> MessageRow {
    let config = &guild_config.fields;
    let author_kind = convert::author_kind(message);
    let include_thread = match location.kind {
        ChannelKind::Forum => config.include_forum_info,
        _ => config.include_thread_info,
    };
    // pins and forwards refer to other messages too, but aren't replies
    let reply_to = message
        .message_reference
        .as_ref()
        .filter(|_| message.kind == MessageType::InlineReply)
        .and_then(|reference| reference.message_id);

    let mut fields = MessageFields {
        thread_id: location.thread.filter(|_| include_thread),
        reply_to_id: reply_to.filter(|_| config.include_reply_to_id),
        edited_at: message
            .edited_timestamp
            .filter(|_| config.include_edited)
            .map(|t| *t),
        embed_count: config
            .include_embed_count
            .then(|| to_count(message.embeds.len())),
        sticker_count: config
            .include_sticker_count
            .then(|| to_count(message.sticker_items.len())),
        mention_count: config.include_mention_count.then(|| {
            count_mentions(
                message.mentions.len(),
                message.mention_roles.len(),
                message.mention_everyone,
            )
        }),
        reactions: config.include_reactions.then(|| {
            message
                .reactions
                .iter()
                .map(|reaction| {
                    let (emoji, name) = emoji_key(&reaction.reaction_type);
                    EmojiCount {
                        emoji,
                        name,
                        count: reaction.count.try_into().unwrap_or(u32::MAX),
                    }
                })
                .collect()
        }),
        reactors: (config.include_reactions && config.include_reactors)
            .then(Vec::new),
        mentions: config
            .include_mentioned_users
            .then(|| mentioned_users(&message.mentions, guild_config)),
        stickers: config.include_stickers.then(|| {
            message
                .sticker_items
                .iter()
                .map(|sticker| StickerRow {
                    id: sticker.id,
                    name: sticker.name.clone(),
                    format: sticker.format_type.into(),
                })
                .collect()
        }),
        ..Default::default()
    };
    set_content(&mut fields, &message.content, config);
    set_attachments(&mut fields, &message.attachments, config);

    MessageRow {
        id: message.id,
        channel_id: location.channel,
        author: convert::user_row(
            &message.author,
            message.member.as_deref().map(convert::partial_member_row),
        ),
        created_at: *message.timestamp,
        kind: message.kind.into(),
        is_bot: author_kind == AuthorKind::Bot,
        is_webhook: author_kind == AuthorKind::Webhook,
        fields,
    }
}

/// Get the fields that an edit changed.
///
/// # Arguments
///
/// - `event` (`&MessageUpdateEvent`) - The edit.
/// - `guild_config` (`&GuildConfig`) - The guild's config.
///
/// # Returns
///
/// - `MessageFields` - The changed fields. The rest are `None`.
pub fn extract_edit(
    event: &MessageUpdateEvent,
    guild_config: &GuildConfig,
) -> MessageFields {
    let config = &guild_config.fields;
    let mentions = event
        .mentions
        .as_ref()
        .zip(event.mention_roles.as_ref())
        .zip(event.mention_everyone);

    let mut fields = MessageFields {
        edited_at: event
            .edited_timestamp
            .filter(|_| config.include_edited)
            .map(|t| *t),
        embed_count: event
            .embeds
            .as_ref()
            .filter(|_| config.include_embed_count)
            .map(|embeds| to_count(embeds.len())),
        mention_count: mentions.filter(|_| config.include_mention_count).map(
            |((users, roles), everyone)| {
                count_mentions(users.len(), roles.len(), everyone)
            },
        ),
        mentions: event
            .mentions
            .as_ref()
            .filter(|_| config.include_mentioned_users)
            .map(|users| mentioned_users(users, guild_config)),
        ..Default::default()
    };
    if let Some(content) = &event.content {
        set_content(&mut fields, content, config);
    }
    if let Some(attachments) = &event.attachments {
        set_attachments(&mut fields, attachments, config);
    }
    fields
}

/// Get how an emoji is stored.
///
/// # Arguments
///
/// - `emoji` (`&ReactionType`) - The emoji.
///
/// # Returns
///
/// - `(String, Option<String>)` - The emoji itself, or the ID and name of a custom emoji.
pub fn emoji_key(emoji: &ReactionType) -> (String, Option<String>) {
    match emoji {
        ReactionType::Custom { id, name, .. } => (id.to_string(), name.clone()),
        ReactionType::Unicode(emoji) => {
            // the same emoji can be written with or without a variation selector
            let known = emojis::get(emoji).map(|e| e.as_str());
            (known.unwrap_or(emoji).to_owned(), None)
        }
        _ => (emoji.to_string(), None),
    }
}

/// Set the fields that come from a message's text.
fn set_content(
    fields: &mut MessageFields,
    content: &str,
    config: &FieldConfig,
) {
    fields.content = config.include_content.then(|| content.to_owned());
    fields.char_count = config
        .include_character_count
        .then(|| to_count(content.chars().count()));
    fields.word_count = config
        .include_word_count
        .then(|| to_count(content.split_whitespace().count()));
    fields.has_link = config
        .include_link_presence
        .then(|| content.contains("https://") || content.contains("http://"));
    fields.emojis = config.include_emojis.then(|| count_emojis(content));
}

/// Set the fields that come from a message's attachments.
fn set_attachments(
    fields: &mut MessageFields,
    attachments: &[Attachment],
    config: &FieldConfig,
) {
    fields.attachment_count = config
        .include_attachment_count
        .then(|| to_count(attachments.len()));
    fields.attachments = config.include_attachment_metadata.then(|| {
        attachments
            .iter()
            .map(|attachment| AttachmentRow {
                id: attachment.id,
                content_type: attachment.content_type.clone(),
                size: attachment.size,
            })
            .collect()
    });
}

/// Get the users mentioned by a message, except for blocked ones.
fn mentioned_users(users: &[User], config: &GuildConfig) -> Vec<UserRow> {
    users
        .iter()
        .filter(|user| !config.blocks_user(user.id))
        .map(|user| convert::user_row(user, None))
        .collect()
}

/// Count the mentions in a message, with @everyone and @here as one.
fn count_mentions(users: usize, roles: usize, everyone: bool) -> u32 {
    to_count(users + roles + usize::from(everyone))
}

/// Count how often each emoji is used in a message's text.
fn count_emojis(text: &str) -> Vec<EmojiCount> {
    let mut counts = BTreeMap::new();
    let mut add = |emoji: &str, name: Option<&str>| {
        counts
            .entry(emoji.to_owned())
            .or_insert_with(|| EmojiCount {
                emoji: emoji.to_owned(),
                name: name.map(Into::into),
                count: 0,
            })
            .count += 1;
    };

    let mut rest = text;
    while !rest.is_empty() {
        if let Some((name, id, after)) = split_custom_emoji(rest) {
            add(id, Some(name));
            rest = after;
            continue;
        }
        // graphemes keep emojis made of several characters in one piece
        let grapheme = rest.graphemes(true).next().unwrap_or(rest);
        if let Some(emoji) = emojis::get(grapheme) {
            add(emoji.as_str(), None);
        }
        rest = &rest[grapheme.len()..];
    }
    counts.into_values().collect()
}

/// Split a custom emoji, like `<:name:123>` or `<a:name:123>`, off the start of
/// some text.
///
/// # Returns
///
/// - `Option<(&str, &str, &str)>` - The emoji's name and ID, and the text after it.
fn split_custom_emoji(text: &str) -> Option<(&str, &str, &str)> {
    let inner = text
        .strip_prefix("<a:")
        .or_else(|| text.strip_prefix("<:"))?;
    let (inner, after) = inner.split_once('>')?;
    let (name, id) = inner.split_once(':')?;

    let valid_name = !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let valid_id = id.bytes().all(|b| b.is_ascii_digit())
        && id.parse::<u64>().is_ok_and(|id| id != 0);
    (valid_name && valid_id).then_some((name, id, after))
}

/// Convert a count to how it's stored.
fn to_count(count: usize) -> u32 {
    count.try_into().unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use serenity::all::{
        AttachmentId, ChannelId, MessageId, StickerId, UserId,
    };

    use super::*;

    fn message() -> Message {
        serde_json::from_value(json!({
            "id": "100",
            "channel_id": "20",
            "author": {
                "id": "3",
                "username": "someone",
                "discriminator": "0",
                "avatar": null,
                "bot": true,
            },
            "content": "héy 👋 <:blob:42>  https://example.com",
            "timestamp": "2026-01-01T00:00:00.123000+00:00",
            "edited_timestamp": "2026-01-02T00:00:00+00:00",
            "tts": false,
            "mention_everyone": true,
            "mentions": [{
                "id": "4",
                "username": "other",
                "discriminator": "0",
                "avatar": null,
            }],
            "mention_roles": ["5", "6"],
            "attachments": [{
                "id": "7",
                "filename": "a.png",
                "size": 1024,
                "url": "",
                "proxy_url": "",
                "content_type": "image/png",
            }],
            "embeds": [{}, {}],
            "sticker_items": [{"id": "1", "name": "s", "format_type": 1}],
            "reactions": [{
                "count": 2,
                "count_details": {"burst": 0, "normal": 2},
                "me": false,
                "me_burst": false,
                "burst_colors": [],
                "emoji": {"id": null, "name": "❤"},
            }],
            "pinned": false,
            "type": 19,
            "message_reference": {"channel_id": "20", "message_id": "99"},
        }))
        .unwrap()
    }

    fn thread(kind: ChannelKind) -> Location {
        Location {
            channel: ChannelId::new(10),
            kind,
            nsfw: false,
            category: None,
            thread: Some(ChannelId::new(20)),
        }
    }

    fn with_fields(fields: FieldConfig) -> GuildConfig {
        GuildConfig {
            fields,
            ..Default::default()
        }
    }

    fn everything() -> GuildConfig {
        with_fields(FieldConfig::everything())
    }

    fn user(id: u64, username: &str, is_bot: bool) -> UserRow {
        UserRow {
            id: UserId::new(id),
            username: username.into(),
            global_name: None,
            is_bot,
            avatar: None,
            member: None,
        }
    }

    fn nothing() -> FieldConfig {
        FieldConfig {
            include_word_count: false,
            include_attachment_count: false,
            include_embed_count: false,
            include_sticker_count: false,
            include_reactions: false,
            ..FieldConfig::minimal()
        }
    }

    fn emoji(emoji: &str, name: Option<&str>, count: u32) -> EmojiCount {
        EmojiCount {
            emoji: emoji.into(),
            name: name.map(Into::into),
            count,
        }
    }

    #[test]
    fn everything_is_extracted() {
        let row =
            extract(&message(), &thread(ChannelKind::Text), &everything());
        let content = "héy 👋 <:blob:42>  https://example.com";
        let expected = MessageRow {
            id: MessageId::new(100),
            channel_id: ChannelId::new(10),
            author: user(3, "someone", true),
            created_at: "2026-01-01T00:00:00.123Z".parse().unwrap(),
            kind: 19,
            is_bot: true,
            is_webhook: false,
            fields: MessageFields {
                thread_id: Some(ChannelId::new(20)),
                reply_to_id: Some(MessageId::new(99)),
                edited_at: Some("2026-01-02T00:00:00Z".parse().unwrap()),
                deleted_at: None,
                content: Some(content.into()),
                char_count: Some(37),
                word_count: Some(4),
                attachment_count: Some(1),
                embed_count: Some(2),
                sticker_count: Some(1),
                mention_count: Some(4),
                has_link: Some(true),
                attachments: Some(vec![AttachmentRow {
                    id: AttachmentId::new(7),
                    content_type: Some("image/png".into()),
                    size: 1024,
                }]),
                reactions: Some(vec![emoji("❤️", None, 2)]),
                reactors: Some(vec![]),
                mentions: Some(vec![user(4, "other", false)]),
                stickers: Some(vec![StickerRow {
                    id: StickerId::new(1),
                    name: "s".into(),
                    format: 1,
                }]),
                emojis: Some(vec![
                    emoji("42", Some("blob"), 1),
                    emoji("👋", None, 1),
                ]),
            },
        };
        assert_eq!(row, expected);
    }

    #[test]
    fn blocked_users_are_not_in_mentions() {
        let mut config = everything();
        config.blacklist.users.insert(UserId::new(4));
        let row = extract(&message(), &thread(ChannelKind::Text), &config);
        assert_eq!(row.fields.mentions, Some(vec![]));
    }

    #[test]
    fn disabled_fields_are_left_out() {
        let row = extract(
            &message(),
            &thread(ChannelKind::Text),
            &with_fields(nothing()),
        );
        assert_eq!(row.fields, MessageFields::default());
    }

    #[test]
    fn collected_but_empty_is_not_the_same_as_left_out() {
        let mut message = message();
        message.content.clear();
        message.attachments.clear();
        message.reactions.clear();
        let fields =
            extract(&message, &thread(ChannelKind::Text), &everything()).fields;
        assert_eq!(fields.char_count, Some(0));
        assert_eq!(fields.has_link, Some(false));
        assert_eq!(fields.attachments, Some(vec![]));
        assert_eq!(fields.reactions, Some(vec![]));
        assert_eq!(fields.emojis, Some(vec![]));
    }

    #[test]
    fn threads_and_forum_posts_have_separate_toggles() {
        for (kind, threads, forums, stored) in [
            (ChannelKind::Text, true, false, true),
            (ChannelKind::Text, false, true, false),
            (ChannelKind::Forum, true, false, false),
            (ChannelKind::Forum, false, true, true),
        ] {
            let config = FieldConfig {
                include_thread_info: threads,
                include_forum_info: forums,
                ..nothing()
            };
            let row = extract(&message(), &thread(kind), &with_fields(config));
            assert_eq!(row.fields.thread_id.is_some(), stored);
        }
    }

    #[test]
    fn only_replies_have_a_reply_id() {
        let mut message = message();
        message.kind = MessageType::Regular; // a forward
        let row = extract(&message, &thread(ChannelKind::Text), &everything());
        assert_eq!(row.fields.reply_to_id, None);
    }

    #[test]
    fn edits_only_have_what_changed() {
        let edit = |extra: serde_json::Value| {
            let mut value = json!({"id": "100", "channel_id": "20"});
            value
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            serde_json::from_value::<MessageUpdateEvent>(value).unwrap()
        };
        let everything = everything();

        // Discord loading a link's preview
        let fields = extract_edit(&edit(json!({"embeds": [{}]})), &everything);
        let expected = MessageFields {
            embed_count: Some(1),
            ..Default::default()
        };
        assert_eq!(fields, expected);

        let event = edit(json!({
            "content": "new text",
            "edited_timestamp": "2026-01-02T00:00:00+00:00",
        }));
        let expected = MessageFields {
            edited_at: Some("2026-01-02T00:00:00Z".parse().unwrap()),
            content: Some("new text".into()),
            char_count: Some(8),
            word_count: Some(2),
            has_link: Some(false),
            emojis: Some(vec![]),
            ..Default::default()
        };
        assert_eq!(extract_edit(&event, &everything), expected);
        assert_eq!(
            extract_edit(&event, &with_fields(nothing())),
            MessageFields::default()
        );
    }

    #[test]
    fn emojis_are_counted() {
        for (text, expected) in [
            ("no emojis, 1 # * :)", vec![]),
            ("👋👋 hi 👋", vec![emoji("👋", None, 3)]),
            // with and without a variation selector
            ("❤️❤", vec![emoji("❤️", None, 2)]),
            // several characters each
            (
                "👩‍👩‍👧🇯🇵👍🏽",
                vec![
                    emoji("🇯🇵", None, 1),
                    emoji("👍🏽", None, 1),
                    emoji("👩‍👩‍👧", None, 1),
                ],
            ),
            (
                "<:a_1:42><a:b:43><:a_1:42>",
                vec![emoji("42", Some("a_1"), 2), emoji("43", Some("b"), 1)],
            ),
            ("<<:a:42>", vec![emoji("42", Some("a"), 1)]),
            // not custom emojis
            ("<:a:0> <:a:b> <::1> <:a:1 <@1> <:a:+1> <:a b:1>", vec![]),
        ] {
            assert_eq!(count_emojis(text), expected, "{text}");
        }
    }
}
