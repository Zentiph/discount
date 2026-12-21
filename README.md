# discount

**discount** is a fully customizable Discord bot backend designed to scan and log messages sent in servers.

The bot itself is self-hosted, meaning everything it collects is stored locally on the machine running the bot.
You decide exactly *where* it looks and *what* it keeps.

## Features

### Scanning & logging

- **Server scans:** scan a server's message history and save it to a local database.
- **Live logging:** messages are logged as they are sent.
- **Backfill on boot:** when the bot starts, it fills in any messages sent while it was offline.
- **Custom time ranges:** limit scanning to any time range you set.

### Per-guild storage & configuration

- **Separate databases per guild:** each server gets its own isolated database.
- **Independent configs:** every guild has its own logging criteria, so you can log two servers in completely different ways.

### Filtering (the *where*)

- **Whitelist or blacklist mode** (blacklist by default):
  - *Blacklist:* everything is logged **except** items you block.
  - *Whitelist:* **only** items you approve are logged.
- **Filter targets:** add users, channels, categories and more to the list.
- **Per-guild filters:** choose whether to include bots, voice channels, and other sources.

### Data selection (the *what*)

- **Choose your fields:** pick which data is stored per guild. For example, for a message you can decide whether to save its content, its attachment count, and so on.
- The goal is full customization, so you can log exactly what you need and nothing more.

## Storage & privacy

All data is kept in local databases on the host machine. Because nothing leaves that machine, the databases are not encrypted by default. Keep the host secure and keep your bot token private.

## Building

discount is written in Rust (edition 2024, with toolchain pinned to `1.85.0` in `rust-toolchain.toml`).

To build the binary, run:
```sh
cargo build --release
```
