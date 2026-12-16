<div align="center">

<img src="crates/app/assets/icon/teams-fast-256.png" alt="Rusty Teams logo" width="112">

# Rusty Teams

**A native Microsoft Teams client, written in Rust. Runs on Windows, Linux and macOS. This fork is for lab testing.**

[![Rust](https://img.shields.io/badge/Rust-2024-dea584?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![GPUI](https://img.shields.io/badge/UI-GPUI-c4642d)](https://www.gpui.rs/)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-3b3b3b)](#platforms)
[![License: MIT](https://img.shields.io/badge/license-MIT-2ea043)](LICENSE)
[![Discord](https://img.shields.io/badge/chat-Discord-5865f2?logo=discord&logoColor=white)](https://discord.gg/SPQQp3DCH)

[Install](#install) · [Features](#features) · [How it works](#how-it-works) · [Roadmap](ROADMAP.md) · [Discord](https://discord.gg/SPQQp3DCH)

https://github.com/user-attachments/assets/64a73c8e-b39c-4b4b-9c9c-74acef432cda

</div>

> [!NOTE]
> Unofficial, not affiliated with Microsoft. It uses the same web APIs as the Teams web app, which can change at any time.

## Install

This development branch has no approved Windows installer. Use synthetic data in an isolated lab. The original project's binaries do not include these changes.

The Windows desktop app uses a separate `RustyTeamsLab` profile. It skips legacy migration, self-updates, desktop MCP and agent startup, app-native dumps and third-party calendar connections. Local support export remains available. Review it privately. Call reports require opt-in.

**On Windows, the home and guest chat databases are always in memory.** Local database settings and queued messages disappear on exit. After identity sync, the Windows app saves draft text and pasted images separately using [per-user DPAPI](docs/decisions/0044-windows-drafts.md). These drafts can survive a restart until cleared, sent or removed during sign-out. Demo drafts stay in memory. The app still uses a web session. Browser profiles, image files, crash logs, downloads, OS paging and pre-existing files are outside this control. Never use a production identity for evaluation.

Windows disables the WebView2 primary-account SSO option and leaves the MSAL key cookie lifetime alone. Existing browser cookies may still sign you in. Profile cleanup failures block startup until a retry succeeds. See [Windows lab behavior](docs/decisions/0043-windows-lab-profile.md).

On a disposable, unjoined Windows VM, disconnect its network and run the following in non-elevated PowerShell 7.2+ from the checkout. Supply the SHA-256 recorded on your build machine. Use only a lab build from this branch. The report path must be new.

```powershell
$digest = Read-Host 'SHA-256 recorded at build time'
./scripts/windows-lab/Test-Lab.ps1 -DisposableVM -Executable .\target\debug\teams.exe -ExpectedSHA256 $digest -Report "$PWD\demo.json"
python .github/scripts/lab_evidence.py .\demo.json $digest
```

The validator checks both profiles, all sample counts and the allowed JSON fields before printing the report. It cannot authenticate who created the report. Socket snapshots can miss short connections. A demo pass leaves deployment blocked and says nothing about signed-in traffic.

Linux and macOS retain disk storage by default. For session-only SQLite there, use `cargo build --locked -p app --features memory-cache` with the platform prerequisites installed. Leave external calendars disconnected in this mode.

## Features

**Chats and channels**

- Pin order, chat folders, hidden teams, Muted and Meeting chats sections
- Channel posts as in Teams: one card per post, latest replies, inline reply, posts with a subject
- Channel tabs, Shared tab, per-channel notifications
- Read receipts, typing indicator, presence, own status and status message
- Activity feed for messages, @mentions and reactions
- Offline full-text search, `Ctrl+K` switcher

**Messages and composer**

- Send, edit, delete, react, quote-reply, forward, save, pin, @mentions
- Images, files, link previews, GIFs, stickers, Adaptive Cards
- Rich text with Markdown shortcuts, emoji picker, `:thumbsup:`-style shortcodes
- Scheduled send (`Ctrl+Shift+Enter`), draft recovery (see the Windows exception above)
- Teams keyboard shortcuts, `Ctrl+.` lists them all

**Calls and meetings**

- 1:1 and group calls, incoming call toast, missed calls in Activity
- Join meetings from their chat: lobby, roster, speaking indicator
- Video, screen sharing, background blur, live captions
- Organizer controls: admit, mute, pin, spotlight, remove
- Mini window while you read other chats

**Calendar**

- Outlook calendar, with optional Google Calendar integration on Linux and macOS

**Agents (MCP) on Linux and macOS**

- Local MCP server, off by default (Settings > MCP)
- Agents read the chats you allow and propose replies or reactions. Check write permissions and review settings before enabling access.
- One-click setup for Claude Code, Codex CLI, Copilot CLI, VS Code and Cursor
- Hand a message to a coding-agent CLI from the message toolbar

**App**

- Externally managed updates on Windows, opt-in updates on Linux
- Guest orgs: switch between your home and guest tenants, with unread counts
- Single instance, tray icon

Settings > Devices lets you opt into pseudonymized call reports. The app retains the newest 30 in `call-reports`.

## Platforms

| | Windows | Linux | macOS |
|---|---|---|---|
| Download | `.exe` (x64, ARM64) | `.tar.gz`, AppImage, deb, rpm, Arch package, Flatpak | `.app` (Apple Silicon, macOS 14+) |
| Sign-in | Embedded WebView2 | Your browser, headless | Your browser, headless |
| Tray | Yes | StatusNotifierItem | Menu bar |
| Updates | External package management only | Asks, when installed under `~/.local`. Flatpak does not check | Opens the release page |

<details>
<summary><b>Sign-in on Linux and macOS</b></summary>

- Uses your default browser if it is Chromium- or Firefox-based, else the first one installed: Chrome, Chromium, Edge, Brave, Helium, Vivaldi, Firefox, Zen, LibreWolf, Floorp.
- Settings > General > Teams session browser picks another one.
- The browser runs headless with its own profile and only shows a window when Teams asks you to sign in.
- `--endpoint` connects to a Chrome you started yourself.

</details>

<details>
<summary><b>Linux details</b></summary>

- **Install:** on first start the app offers to install itself to `~/.local/share/rusty-teams/teams` and add a menu entry. Settings > General can install, replace or remove it. A deb, rpm, Flatpak, Nix or AppImage install brings its own menu entry, so the app neither offers nor shows the install there; a copy installed before can still be removed.
- **Tray:** any StatusNotifierItem host, also from the Flatpak: KDE Plasma natively, GNOME with the AppIndicator extension, a Quickshell bar on Hyprland.
- **Window id:** `rusty-teams`, for window manager rules.
- **Screen sharing on Wayland:** uses the desktop ScreenCast portal (KDE, GNOME, Hyprland).
- **Runtime:** calls need glib.

</details>

<details>
<summary><b>Google Calendar on Linux and macOS</b></summary>

1. Settings > Calendar accounts > Connect Google.
2. Finish sign-in in the browser. Stop if Google cannot verify the app.
3. Pick the home calendar and optional extra calendars to write new meetings to.

Release builds include an OAuth client. To use your own, paste its client ID and secret on the same page. Local builds without a built-in client read `TEAMS_GOOGLE_CLIENT_ID` and `TEAMS_GOOGLE_CLIENT_SECRET`.

</details>

## How it works

Rusty Teams signs you in through a hidden Teams web page and borrows that page's tokens for its API calls.

```
+--------------------------- Rusty Teams (Rust) ---------------------------+
|  app        window: sidebar, conversation, composer, calls               |
|  app-state  session that window reads and writes                         |
|  core       sync engine and the draft model                              |
|  store      SQLite cache and search                                      |
|  calling    signaling and libwebrtc                                      |
|  graph      Microsoft Graph                                              |
|  chatsvc    realtime, pins, folders, receipts                            |
|  session    requests inside the Teams page                               |
|  mcp        local MCP server                                             |
+------------------------------------|-------------------------------------+
                                     | DevTools protocol (CDP)
+------------------------------------v-------------------------------------+
|  Hidden browser page on teams.cloud.microsoft, own profile               |
|  webview: WebView2 (Windows)   or   browser: Chrome with a debug port    |
+------------------------------------|-------------------------------------+
                                     | HTTPS with the page's own MSAL tokens
               Graph  |  chat service (ic3)  |  presence  |  Trouter socket
```

<details>
<summary><b>Sign-in and tokens</b></summary>

1. A hidden browser page loads Teams web with its own profile. Windows uses a separate WebView2 profile. On Linux an identity broker may provide SSO. Verify Conditional Access in a test tenant.
2. If Teams asks for a login, the login window shows itself. Afterwards the page stays parked in the background.
3. A small script (`crates/session/assets/fetch.js`) picks the matching token from the page's MSAL cache and refreshes it when needed.
4. Rust sends requests with access tokens. The sign-in browser can retain session data on disk. The 90-day cache-key cookie extension is disabled on Windows. `TEAMS_PAGE_FETCH=1` sends everything through the page instead.
5. The Trouter socket is opened from Rust too, so the page can stay parked during a call.

On Linux and macOS, Google Calendar refresh tokens use the OS keyring, keyed by account id; access tokens stay in memory. Existing plaintext Google tokens are removed from calendar metadata only after their keyring write succeeds. If the keyring is unavailable, the existing tokens remain in the private database and migration retries after restart. Inactive organizations keep their legacy plaintext tokens until that organization's calendar accounts are loaded. Connecting a Google account requires an available keyring.

</details>

<details>
<summary><b>Data flow</b></summary>

| Step | What happens |
|---|---|
| Start | The Windows desktop starts with a fresh SQLite database |
| Sync | `core` fetches chats and channels from Graph with delta queries, pins and folders from the chat service |
| Live | `chatsvc` keeps the Trouter socket open. An event only says "something changed", the content is then fetched fresh |
| Write | Sends, edits and reactions go out through Graph or the chat service, then the cache updates |
| Search | Local FTS5 index over cached messages |

</details>

<details>
<summary><b>Crates</b></summary>

| Crate | Job |
|---|---|
| `app` | GPUI desktop app, binary `teams` |
| `app-state` | Session the window reads and writes: chats, rows, call actions |
| `app-call-model` | Call window state: tiles, roster, stage, captions |
| `app-ui-kit` | Shared widgets: message text, layout, settings controls |
| `app-base` | Theme, formatting, diagnostics, images, updater |
| `agents` | Local coding-agent CLIs: profiles, actions, running a prompt |
| `core` | Sync engine, draft model, people ranking, cards |
| `store` | SQLite cache, migrations, search, image file cache |
| `calling` | Native calls: Teams signaling, SDP translation, libwebrtc audio and video |
| `mcp` | Local MCP server |
| `graph` | Typed Microsoft Graph client with batching and paging |
| `chatsvc` | Teams chat service: Trouter realtime, pins, folders, receipts |
| `session` | `Transport` trait, CDP session, in-page fetch |
| `webview` | Hidden WebView2 host (Windows only) |
| `browser` | Chrome lifecycle and watchdog for the CDP transport |
| `cli` | `teams-probe`, a read-only end-to-end check |

</details>

## Build from source

```bash
cargo run --release -p app
```

`cargo run -p app -- --demo` starts with demo data and no account.

<details>
<summary><b>Build dependencies and scripts</b></summary>

Linux needs clang 21+ (from [apt.llvm.org](https://apt.llvm.org) if your distro ships an older one), mold and these libraries:

```bash
sudo apt install clang mold sccache pkg-config libclang-dev libglib2.0-dev libfontconfig-dev \
  libasound2-dev libpulse-dev libva-dev libxkbcommon-dev libxkbcommon-x11-dev libx11-dev \
  libxcb1-dev libxext-dev libxfixes-dev libxdamage-dev libxrandr-dev libxcomposite-dev \
  libwayland-dev libpipewire-0.3-dev
```

| Task | Command |
|---|---|
| Tests | `cargo test` |
| Windows cross-build from WSL or Linux, outside the verified CI staging path | `scripts/build-windows.sh crates/app teams` |
| macOS `.app` for Apple Silicon (Xcode CLT only) | `scripts/build-macos.sh crates/app teams` |
| macOS `.app` for Intel Macs (Xcode CLT only) | `MACOS_TARGET=x86_64-apple-darwin scripts/build-macos.sh crates/app teams` |
| Linux packages in `dist/release` (deb and rpm need [nfpm](https://nfpm.goreleaser.com)) | `packaging/linux/package.sh` |
| Against Chrome on a debug port | `cargo run -p app -- --endpoint http://127.0.0.1:9222` |

</details>

Contributing: see [CONTRIBUTING.md](CONTRIBUTING.md). [AGENTS.md](AGENTS.md) maps each area to its files.

## License

[MIT](LICENSE)

## Star History

<a href="https://www.star-history.com/?repos=danieldaeschle%2Frusty-teams&type=date&legend=bottom-right">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=danieldaeschle/rusty-teams&type=date&theme=dark&legend=bottom-right" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=danieldaeschle/rusty-teams&type=date&legend=bottom-right" />
   <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=danieldaeschle/rusty-teams&type=date&legend=bottom-right" />
 </picture>
</a>
