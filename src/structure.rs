//! Works out which channels of a guild to store the names of.
//!
//! Those that can never have logged messages are left out.

use std::collections::HashMap;

use serenity::all::{ChannelId, ChannelType, GuildChannel};

use crate::{
    bot::convert,
    config::guild_config::GuildConfig,
    db::names::ChannelRow,
    filters::{ChannelKind, allows_location, allows_threads_in},
};

/// Get the row to store for a channel, category, or thread.
///
/// # Arguments
///
/// - `channel` (`&GuildChannel`) - The channel.
/// - `channels` (`&HashMap<ChannelId, GuildChannel>`) - The guild's channels, without threads.
/// - `config` (`&GuildConfig`) - The guild's config.
///
/// # Returns
///
/// - `Option<ChannelRow>` - The row, or `None` if nothing in it can be logged.
pub fn channel_row(
    channel: &GuildChannel,
    channels: &HashMap<ChannelId, GuildChannel>,
    config: &GuildConfig,
) -> Option<ChannelRow> {
    let (kind, nsfw) = if channel.kind == ChannelType::Category {
        let is_used = channels.values().any(|child| {
            child.parent_id == Some(channel.id)
                && child.kind != ChannelType::Category
                && channel_row(child, channels, config).is_some()
        });
        is_used.then_some(("category", false))?
    } else {
        let location = convert::location(channel, channels)?;
        let is_thread = location.thread.is_some();
        let is_used = allows_location(&location, config)
            || (!is_thread && allows_threads_in(&location, config));
        let kind = match location.kind {
            _ if is_thread => "thread",
            ChannelKind::Text => "text",
            ChannelKind::Announcement => "announcement",
            ChannelKind::Forum => "forum",
            ChannelKind::Voice => "voice",
            ChannelKind::Stage => "stage",
        };
        is_used.then_some((kind, location.nsfw))?
    };
    Some(ChannelRow {
        id: channel.id,
        name: channel.name.clone(),
        kind,
        parent: channel.parent_id,
        nsfw,
    })
}

/// Get the rows to store for a channel that changed.
///
/// This includes what it's in, since that may not have been used before.
///
/// # Arguments
///
/// - `channel` (`&GuildChannel`) - The channel, category, or thread.
/// - `channels` (`&HashMap<ChannelId, GuildChannel>`) - The guild's channels, without threads.
/// - `config` (`&GuildConfig`) - The guild's config.
///
/// # Returns
///
/// - `Vec<ChannelRow>` - The rows. Empty if nothing in the channel can be logged.
pub fn changed_rows(
    channel: &GuildChannel,
    channels: &HashMap<ChannelId, GuildChannel>,
    config: &GuildConfig,
) -> Vec<ChannelRow> {
    let mut rows = Vec::new();
    let mut next = Some(channel);
    // a thread is in a channel, which is in a category
    while let Some(channel) = next {
        let Some(row) = channel_row(channel, channels, config) else {
            break;
        };
        next = row.parent.and_then(|parent| channels.get(&parent));
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn channel(id: u64, kind: u8, parent: Option<u64>) -> GuildChannel {
        serde_json::from_value(json!({
            "id": id.to_string(),
            "guild_id": "1",
            "type": kind,
            "name": format!("c{id}"),
            "position": 0,
            "permission_overwrites": [],
            "parent_id": parent.map(|id| id.to_string()),
            "nsfw": id == 10,
        }))
        .unwrap()
    }

    /// Categories 1 and 2, with text channel 10 and voice channel 20 in them.
    fn channels() -> HashMap<ChannelId, GuildChannel> {
        [
            channel(1, 4, None),
            channel(2, 4, None),
            channel(10, 0, Some(1)),
            channel(20, 2, Some(2)),
        ]
        .into_iter()
        .map(|channel| (channel.id, channel))
        .collect()
    }

    fn stored(config: &str) -> Vec<u64> {
        let (channels, config) = (channels(), toml::from_str(config).unwrap());
        let mut ids: Vec<_> = channels
            .values()
            .filter_map(|c| channel_row(c, &channels, &config))
            .map(|row| row.id.get())
            .collect();
        ids.sort_unstable();
        ids
    }

    #[test]
    fn unused_channels_are_left_out() {
        assert_eq!(stored(""), [1, 2, 10, 20]);
        assert_eq!(stored("[blacklist]\nchannels = [10]"), [2, 20]);
        assert_eq!(
            stored("[filters]\ninclude_voice_channels = false"),
            [1, 10]
        );
        let whitelist = "filter_mode = \"Whitelist\"\n[whitelist]\n";
        assert_eq!(stored(&format!("{whitelist}categories = [2]")), [2, 20]);
    }

    #[test]
    fn changes_include_parents() {
        let channels = channels();
        let config = GuildConfig::default();
        let rows =
            changed_rows(&channel(100, 11, Some(10)), &channels, &config);
        let row = |id, kind, parent, nsfw| ChannelRow {
            id: ChannelId::new(id),
            name: format!("c{id}"),
            kind,
            parent,
            nsfw,
        };
        assert_eq!(
            rows,
            [
                row(100, "thread", Some(ChannelId::new(10)), true),
                row(10, "text", Some(ChannelId::new(1)), true),
                row(1, "category", None, false),
            ]
        );

        let config = toml::from_str("[blacklist]\nthreads = [100]").unwrap();
        let thread = channel(100, 11, Some(10));
        assert!(changed_rows(&thread, &channels, &config).is_empty());
    }
}
