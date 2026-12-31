# discount

**discount** is a fully customizable Discord bot backend designed to scan and log messages sent in servers.

The bot itself is self-hosted, meaning everything it collects is stored locally on the machine running the bot.
You decide exactly *where* it looks and *what* it keeps.

## Features

### Scanning & logging (WIP)

- **Server scans:** scan a server's message history and save it to a local database.
- **Live logging:** messages are logged as they are sent.
- **Backfill on boot:** when the bot starts, it fills in any messages sent while it was offline.
- **Custom time ranges:** limit scanning to any time range you set.

### Per-guild storage & configuration (WIP)

- **Separate databases per guild:** each server gets its own isolated database.
- **Independent configs:** every guild has its own logging criteria, so you can log two servers in completely different ways.

### Filtering (the *where*) (WIP)

- **Whitelist or blacklist mode** (blacklist by default):
  - *Blacklist:* everything is logged **except** items you block.
  - *Whitelist:* **only** items you approve are logged.
- **Filter targets:** add users, channels, categories and more to the list.
- **Per-guild filters:** choose whether to include bots, voice channels, and other sources.

### Data selection (the *what*) (WIP)

- **Choose your fields:** pick which data is stored per guild. For example, for a message you can decide whether to save its content, its attachment count, and so on.
- The goal is full customization, so you can log exactly what you need and nothing more.

## Storage & privacy

All data is kept in local databases on the host machine. Because nothing leaves that machine, the databases are not encrypted by default. Keep the host secure and keep your bot token private.

## Building

discount is written in Rust.

To build the binary, run:
```sh
cargo build --release
```

## Before Running

To be able to run the program successfully, you'll need to:

1. Set up your Discord bot
   * Create or use an existing bot in the Discord Developer Portal (you'll need its token so the backend can log in).
   * Ensure your bot has the message content privileged gateway intent enabled.
2. Set up your environment
   * Ensure a `DISCORD_TOKEN` environment variable exists (either through docker/systemd or a .env file) so the backend can log in as your bot.
   * (OPTIONAL) To use `/wrapped`, set `WRAPPED_SECRET` to at least 32 random characters, and `site_url` in your config. Anyone who has this secret can open everyone's wrapped, so keep it private.
   * Check [.env.example](.env.example) to see what variables should/can be set.
3. (OPTIONAL) Set up your config
   * The program reads from a `discount.toml` file in the same directory it's ran from. See the existing [discount.toml](discount.toml) in the project root for an example.

## Running

Simply run the built binary from above:
```sh
./target/release/discount  # or discount.exe
```

Or run it through cargo:
```sh
cargo run
```