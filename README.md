<p align="center"><img src="assets/icons/app.png" width="128" alt="Bot Central"></p>

# Bot Central

A small desktop app to run **Minecraft bots** for **Java and Bedrock Edition** and give each bot
its own commands. Written in Rust, runs on Windows and on a Raspberry Pi.

> Only use bots on servers where bots are allowed. Many public servers ban them.

## Download

Get **Bot-Central-Setup.exe** from the [latest release](../../releases/latest), run it, done.
Uninstall it like any other program (Windows Settings → Apps).

## Features

- **Java and Bedrock bots** – sign in with your Microsoft account, one bot per account and edition
- **Stays signed in** – only a Microsoft sign-in token is saved on your PC, never your password
- **Per-bot commands** – chat, server commands, *go to X Y Z*, *follow player*, stop
- **Path finding (Bedrock)** – the bot reads the world around it and walks around obstacles
- **Chest menus** – when a server opens a menu (e.g. `/ah`), it shows up in the app and you can click it
- **Saved servers** – separate lists for Java and Bedrock
- **New Bedrock servers** – supports the newer NetherNet/WebRTC way of joining as well as RakNet
- **Low memory** – about 100 MB with the window, about 30 MB without (`--headless`)

## Usage

1. Click **+ Java** or **+ Bedrock** and sign in with the code shown (a private browser window helps
   when you use several accounts).
2. Add a server with **+ Server** (Java usually port 25565, Bedrock 19132).
3. Select the bot, choose the server, press **Start**.

### Without a window

```
bot-central.exe --headless              start all signed-in bots that have a server
bot-central.exe --headless BotName      start only this bot
```

Then type commands: `help`, `list`, `start <bot>`, `stop <bot>`, `chat <bot> <text>`,
`cmd <bot> /command`, `goto <bot> x y z`, `follow <bot> <player>`, `halt <bot>`, `quit`.

## Privacy and security

- You type your password only on Microsoft's own sign-in page. The app never sees it.
- Saved sign-ins are in `accounts.json` next to the program. Anyone with that file can use your
  accounts – don't share it. Deleting a bot also removes its saved sign-in.
- The app talks only to Microsoft/Xbox/Minecraft services and the servers you choose.

## Build from source

Needs [Rust](https://rustup.rs) (the right nightly is picked automatically from `rust-toolchain.toml`).

```
cargo build --release
```

The installer is made with [Inno Setup](https://jrsoftware.org/isinfo.php) from `installer/bot-central.iss`.
Every tag `v*` builds the setup on GitHub Actions and attaches it to the release.

## License

MIT – see [LICENSE](LICENSE). Third-party code: see [THIRD-PARTY.md](THIRD-PARTY.md).
Not affiliated with Mojang or Microsoft.
