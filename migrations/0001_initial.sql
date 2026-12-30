-- The schema of a single guild's database.
--
-- Conventions:
--   * Discord IDs (snowflakes) are stored as INTEGER.
--   * Timestamps are INTEGER unix milliseconds in UTC, and end in "_at".
--   * Booleans are INTEGER 0 or 1.
--   * A NULL in an optional column means the field was not collected (its
--     toggle was off) or does not apply to the row.
--
-- Once released, never edit a migration: databases that already ran it will
-- refuse to open. Add a new file instead.

CREATE TABLE messages (
    id               INTEGER PRIMARY KEY,
    -- the parent channel if sent in a thread or forum post
    channel_id       INTEGER NOT NULL,
    author_id        INTEGER NOT NULL,
    created_at       INTEGER NOT NULL,
    -- Discord's numeric message type (0 = regular, 19 = reply, ...)
    kind             INTEGER NOT NULL,
    is_bot           INTEGER NOT NULL CHECK (is_bot IN (0, 1)),
    is_webhook       INTEGER NOT NULL CHECK (is_webhook IN (0, 1)),

    -- optional fields
    thread_id        INTEGER,
    -- not a foreign key, since the replied-to message may not be logged
    reply_to_id      INTEGER,
    edited_at        INTEGER,
    deleted_at       INTEGER,
    content          TEXT,
    char_count       INTEGER,
    word_count       INTEGER,
    attachment_count INTEGER,
    embed_count      INTEGER,
    sticker_count    INTEGER,
    mention_count    INTEGER,
    has_link         INTEGER CHECK (has_link IN (0, 1))
) STRICT;

CREATE INDEX messages_by_author ON messages (author_id, created_at);
CREATE INDEX messages_by_channel ON messages (channel_id, created_at);
CREATE INDEX messages_by_time ON messages (created_at);

CREATE TABLE message_attachments (
    id           INTEGER PRIMARY KEY,
    message_id   INTEGER NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    content_type TEXT,
    -- in bytes
    size         INTEGER NOT NULL
) STRICT;

CREATE INDEX message_attachments_by_message ON message_attachments (message_id);

-- "emoji" is the emoji itself, or the ID of a custom emoji.
-- Custom emojis can be renamed, so their name is only for display.

CREATE TABLE message_reactions (
    message_id INTEGER NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    emoji      TEXT NOT NULL,
    emoji_name TEXT,
    count      INTEGER NOT NULL,
    PRIMARY KEY (message_id, emoji)
) STRICT, WITHOUT ROWID;

-- emojis used in a message's text
CREATE TABLE message_emojis (
    message_id INTEGER NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    emoji      TEXT NOT NULL,
    emoji_name TEXT,
    count      INTEGER NOT NULL,
    PRIMARY KEY (message_id, emoji)
) STRICT, WITHOUT ROWID;

CREATE TABLE users (
    id            INTEGER PRIMARY KEY,
    username      TEXT NOT NULL,
    global_name   TEXT,
    is_bot        INTEGER NOT NULL CHECK (is_bot IN (0, 1)),
    first_seen_at INTEGER NOT NULL,
    last_seen_at  INTEGER NOT NULL
) STRICT;

-- includes categories and threads
CREATE TABLE channels (
    id        INTEGER PRIMARY KEY,
    name      TEXT NOT NULL,
    kind      TEXT NOT NULL CHECK (kind IN (
        'text', 'announcement', 'forum', 'voice', 'stage', 'category', 'thread'
    )),
    -- the category of a channel, or the channel of a thread
    parent_id INTEGER,
    nsfw      INTEGER NOT NULL CHECK (nsfw IN (0, 1))
) STRICT;

CREATE INDEX channels_by_parent ON channels (parent_id);

-- where to resume logging from, per channel or thread
CREATE TABLE channel_sync_state (
    channel_id             INTEGER PRIMARY KEY,
    last_logged_message_id INTEGER,
    last_synced_at         INTEGER NOT NULL
) STRICT;

-- a single row holding the serialized GuildConfig
CREATE TABLE guild_config (
    id         INTEGER PRIMARY KEY CHECK (id = 1),
    version    INTEGER NOT NULL,
    config     TEXT NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;

-- a single row; the schema version is tracked by sqlx in _sqlx_migrations
CREATE TABLE meta (
    id         INTEGER PRIMARY KEY CHECK (id = 1),
    created_at INTEGER NOT NULL
) STRICT;

INSERT INTO meta (id, created_at)
VALUES (1, CAST(unixepoch('subsec') * 1000 AS INTEGER));
