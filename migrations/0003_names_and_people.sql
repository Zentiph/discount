-- Avatars and icons are hashes, to be used in Discord's image URLs:
--   https://cdn.discordapp.com/avatars/<user id>/<avatar>.png
--   https://cdn.discordapp.com/guilds/<guild id>/users/<user id>/avatars/<member_avatar>.png
--   https://cdn.discordapp.com/icons/<guild id>/<guild_icon>.png
ALTER TABLE users ADD COLUMN avatar TEXT;

-- these are only for members of the guild
ALTER TABLE users ADD COLUMN nickname TEXT;
ALTER TABLE users ADD COLUMN member_avatar TEXT;
ALTER TABLE users ADD COLUMN joined_at INTEGER;
-- when the member columns were last updated, or NULL if never
ALTER TABLE users ADD COLUMN member_checked_at INTEGER;

ALTER TABLE meta ADD COLUMN guild_name TEXT;
ALTER TABLE meta ADD COLUMN guild_icon TEXT;

-- includes the author of a replied-to message, if the reply pinged them
CREATE TABLE message_mentions (
    message_id INTEGER NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    user_id    INTEGER NOT NULL,
    PRIMARY KEY (message_id, user_id)
) STRICT, WITHOUT ROWID;

CREATE INDEX message_mentions_by_user ON message_mentions (user_id);

CREATE TABLE message_stickers (
    message_id INTEGER NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    sticker_id INTEGER NOT NULL,
    name       TEXT NOT NULL,
    -- Discord's numeric format (1 = PNG, 2 = APNG, 3 = Lottie, 4 = GIF)
    format     INTEGER NOT NULL,
    PRIMARY KEY (message_id, sticker_id)
) STRICT, WITHOUT ROWID;

-- who is behind the counts in message_reactions
CREATE TABLE message_reactors (
    message_id INTEGER NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    emoji      TEXT NOT NULL,
    user_id    INTEGER NOT NULL,
    PRIMARY KEY (message_id, emoji, user_id)
) STRICT, WITHOUT ROWID;

CREATE INDEX message_reactors_by_user ON message_reactors (user_id);
