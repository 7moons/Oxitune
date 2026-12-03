<h1 align="center">Oxitune</h1>

<p align="center">
  <img src="src-tauri/icons/icon.png" width="112" alt="Oxitune logo">
</p>

<p align="center">
  <b>YouTube Music on the desktop, done properly.</b><br>
  Media keys, synced lyrics, a 10-band equalizer, Discord status, Listen Together and a phone remote, for Linux and Windows. The Linux package is 8 MB.
</p>

<p align="center">
  <a href="https://github.com/7moons/Oxitune/actions/workflows/ci.yml"><img src="https://github.com/7moons/Oxitune/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/7moons/Oxitune/releases/latest"><img src="https://img.shields.io/github/v/release/7moons/Oxitune?style=flat-square&amp;color=3f3f46" alt="release"></a>
  <a href="https://github.com/7moons/Oxitune/releases"><img src="https://img.shields.io/github/downloads/7moons/Oxitune/total?style=flat-square&amp;color=3f3f46" alt="downloads"></a>
  <img src="https://img.shields.io/badge/platform-Linux%20%7C%20Windows-3f3f46?style=flat-square" alt="Linux and Windows">
  <img src="https://img.shields.io/badge/Tauri-v2-3f3f46?style=flat-square&amp;logo=tauri&amp;logoColor=white" alt="Tauri v2">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--only-3f3f46?style=flat-square" alt="GPL-3.0-only"></a>
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#features">Features</a> ·
  <a href="#screenshots">Screenshots</a> ·
  <a href="#plugins">Plugins</a> ·
  <a href="#how-it-compares">Comparison</a> ·
  <a href="#security">Security</a> ·
  <a href="#limits">Limits</a> ·
  <a href="#development">Development</a> ·
  <a href="#legal">Legal</a>
</p>

<p align="center">
  <a href="docs/images/cinema.webp"><img src="docs/images/cinema.webp" width="1000" alt="Oxitune playing a song in cinema mode with ambient lighting"></a><br>
  <sub>Cinema mode with ambient lighting. Open the image to see the full 1600 × 1000 capture.</sub>
</p>

| **8 MB** | **16 MB** | **~530 ms** | **357 MB** |
| :---: | :---: | :---: | :---: |
| Linux `.deb` (v0.4.1: 7.98 MB; the AppImage is 88 MB) | the whole binary | from launch to the window on screen | memory at idle, every process (PSS) |

Release build on Linux (WebKitGTK), measured without YouTube Music loaded, so these are the app's
own costs: the YouTube Music page adds its own memory on top. Windows (WebView2) has not been
measured yet.

> Oxitune is an independent, unofficial project. It is not affiliated with, endorsed by or
> sponsored by Google LLC or YouTube. See [Legal](#legal).

## Why Oxitune

- **The real YouTube Music.** Oxitune opens music.youtube.com itself, signed in to your own
  account, and builds around it. Nothing is reimplemented or scraped, so the catalog, your
  library and your recommendations are exactly what you get on the web.
- **A player that belongs on a desktop.** Media keys and the system's media controls, a tray
  menu, global shortcuts, a mini player that stays on top, notifications, sleep inhibition while
  playing and pause on screen lock.
- **Sound you can shape.** A 10-band equalizer with presets, preamp, loudness normalization,
  crossfade, silence skipping and speed with pitch preservation.
- **Lyrics that keep time.** Synced, word by word where the source has it, from eight providers,
  in YouTube Music's own Lyrics tab, the mini player and a fullscreen view.
- **Music together.** Listen Together keeps friends on the same song at the same moment, on your
  network or over the internet, end-to-end encrypted.
- **Small and locked down.** A Tauri app in Rust: the YouTube Music page can reach two narrow,
  validated commands and nothing else, and every update is signed.
- **Yours to extend.** A versioned plugin API with a closed set of permissions and signed
  registries. Oxitune's own features are plugins on that same API.

## Install

Download from the [latest release](https://github.com/7moons/Oxitune/releases/latest):

| System | File | Notes |
| --- | --- | --- |
| Debian, Ubuntu, Mint | `Oxitune_<version>_amd64.deb` | `sudo apt install ./Oxitune_*.deb` |
| Fedora, openSUSE | `Oxitune-<version>-1.x86_64.rpm` | `sudo dnf install ./Oxitune-*.rpm` |
| Any Linux | `Oxitune_<version>_amd64.AppImage` | `chmod +x` and run |
| Windows 10 and 11 | `Oxitune_<version>_x64-setup.exe` | per-user install, no administrator rights |
| Windows, managed | `Oxitune_<version>_x64_en-US.msi` | for deployment tools |

The AppImage and both Windows installers update themselves: Oxitune checks in the background,
offers the new version and verifies both signatures with the keys built into the app before it runs.
`.deb` and `.rpm` installs are updated by installing the new package. The Windows installers are
not code-signed yet, so SmartScreen asks once on first run.

Every release file has a build provenance attestation from GitHub Actions. To check a download:

```bash
gh attestation verify Oxitune_<version>_amd64.deb --repo 7moons/Oxitune
```

Questions and ideas are welcome in [Discussions](https://github.com/7moons/Oxitune/discussions).

To build it yourself, see [Development](#development).

## Features

| | Feature | What you get |
| --- | --- | --- |
| **Audio** | Equalizer | 10 bands (32 Hz to 16 kHz), presets and your own, preamp from −24 to +24 dB, a remembered equalizer per output device (Windows, Linux with PulseAudio or PipeWire) |
| | Loudness | Quiet songs raised to the level of the rest from YouTube's own loudness figure, with a limiter instead of a compressor |
| | Transitions | Crossfade (0 to 12 s, a fade through the song change), skip silence at the start and end of songs |
| | Overlap (experimental) | The next song starts under the end of the current one in a second player, then YouTube Music's player takes over; needs yt-dlp, off by default, falls back to the ordinary crossfade |
| | Speed | 0.5× to 2×, optionally keeping the pitch |
| **Desktop** | Media controls | MPRIS on Linux, SMTC on Windows, taskbar preview buttons on Windows |
| | Discord | Rich Presence with the current song and an optional "Listen along" button |
| | Everyday | Tray menu, configurable global shortcuts, notifications, scroll-wheel volume |
| | Behaviour | Sleep inhibition while playing, pause on screen lock, resume the last song, optional autostart, no "Continue watching?" pauses |
| | Listening stats | Time listened, plays, top songs and artists and the last 30 days, kept on your computer only; export or delete anytime; their own window |
| | Usage data | Off by default. If you turn it on: version, system, processor type and interface language, at most once a day ([details](docs/telemetry.md)) |
| | Robustness | Single instance, an offline screen that retries by itself, crash reports in the logs folder |
| | First launch | A short welcome that sets up the essentials and says what goes online, then tips in YouTube Music; again anytime from Settings → About |
| **Lyrics** | Sources | Local `.lrc` and tags, lrc.red, LRCLIB, YouTube Music, Genius; Unison, Musixmatch and NetEase optional |
| | Display | Word-by-word highlighting, duet voices, background vocals, six looks, a fullscreen view |
| | Control | Per-song timing offsets, a "wrong lyrics?" picker, seek by clicking a line |
| | Languages | Optional translation and romanization (through Google Translate, off by default) |
| **Together** | Listen Together | Same song, same moment, over LAN or public MQTT brokers |
| | Roles | Host, moderator, DJ and listener, join approval, vote to skip, reactions, a shared queue, host handoff |
| **Remote** | Phone remote | Playback, volume, queue and search from a phone's browser, paired by QR code; off by default |
| **Library** | Local files | MP3, FLAC, M4A, OGG, Opus and WAV from your music folder, in their own window |
| | Mini player | Always on top, with cover art and lyrics |
| **Look** | Ambient lighting | A soft wash of the current cover behind the page, its color as the accent |
| | Custom CSS | Your own styles over YouTube Music |
| **Data** | One folder | Everything in `~/.oxitune/`, owner-only, with rotated logs |
| | Backup | Export every setting to one file and import it elsewhere |

English and Polish, following the system or YouTube Music language.

## Screenshots

Captured from Oxitune 0.4.0 on Linux, in English and signed out of YouTube Music,
with a song playing. Listen Together shows its setup window, not an active session.
Click an image to open the original capture.

<table>
  <tr>
    <td width="50%" align="center" valign="top"><a href="docs/images/cinema.webp"><img src="docs/images/cinema.webp" width="480" alt="Player in cinema mode with ambient lighting"></a><br><sub><b>Cinema + ambient</b><br>The player with cover-based background lighting.</sub></td>
    <td width="50%" align="center" valign="top"><a href="docs/images/mini-player.webp"><img src="docs/images/mini-player.webp" width="240" alt="Mini player showing the current song and playback controls"></a><br><sub><b>Mini player</b><br>The current song and playback controls in a compact window.</sub></td>
  </tr>
  <tr>
    <td align="center" valign="top"><a href="docs/images/lyrics.webp"><img src="docs/images/lyrics.webp" width="480" alt="Oxitune player with song lyrics"></a><br><sub><b>Player + lyrics</b><br>Playback alongside the current song's lyrics.</sub></td>
    <td align="center" valign="top"><a href="docs/images/listen-together.webp"><img src="docs/images/listen-together.webp" width="480" alt="Listen Together setup window"></a><br><sub><b>Listen Together</b><br>Start a listening session or join one with a code.</sub></td>
  </tr>
  <tr>
    <td align="center" valign="top"><a href="docs/images/settings.webp"><img src="docs/images/settings.webp" width="480" alt="Oxitune settings window"></a><br><sub><b>Settings</b><br>Configure Oxitune's desktop features.</sub></td>
    <td align="center" valign="top"><a href="docs/images/welcome.webp"><img src="docs/images/welcome.webp" width="480" alt="First page of Oxitune onboarding"></a><br><sub><b>Welcome</b><br>The first page shown during initial setup.</sub></td>
  </tr>
</table>

## Plugins

Plugins add features without touching the app. Each one declares what it may do in its manifest,
from a closed set of permissions, and you see that list before installing and again before any
update that asks for more.

| Source | How it is trusted |
| --- | --- |
| The official registry, [7moons/oxitune-plugins](https://github.com/7moons/oxitune-plugins) | Built in; its index needs both a minisign and an SLH-DSA signature from keys built into Oxitune |
| Registries you add | Settings → Plugins → Registries, with that registry's own public keys, pinned; one without a post-quantum key stays blocked until you allow it |
| A folder on disk | Developer mode only, with a warning |

Every archive must match the checksum in its signed index, installs are atomic, network access is
limited to the hosts a plugin lists, and a plugin that keeps failing is switched off. The official
registry has an example theme, SponsorBlock, an ad blocker and a song saver that uses
[yt-dlp](https://github.com/yt-dlp/yt-dlp).

Writing one: [`docs/PLUGIN_API.md`](docs/PLUGIN_API.md), and the
[example theme](https://github.com/7moons/oxitune-plugins/tree/main/plugins/app.oxitune.example-theme)
to start from.

## How it compares

| | Oxitune | music.youtube.com in a browser |
| --- | :---: | :---: |
| Your library, playlists and recommendations | ✓ | ✓ |
| Media keys and system media controls | ✓ | ✓ |
| Own window, tray and global shortcuts | ✓ | – |
| Always-on-top mini player with lyrics | ✓ | – |
| Synced lyrics from several providers, word by word | ✓ | some songs |
| 10-band equalizer, crossfade, skip silence | ✓ | extension |
| Discord Rich Presence | ✓ | extension |
| Listening together in sync, end-to-end encrypted | ✓ | – |
| Phone remote over Wi-Fi | ✓ | – |
| Local music files in the same app | ✓ | – |
| Signed plugins with declared permissions | ✓ | extensions, broad permissions |
| Memory used by the app itself at idle | 357 MB | one more browser tab |

A browser tab is the lighter choice if you only ever play music in the background. Oxitune is for
when YouTube Music is your music player.

## Security

- **The page is fenced in.** music.youtube.com runs in its own capability with two commands, a
  validated bridge for player state, lyrics, Listen Together and the remote, and nothing else: no
  files, no settings, no updater, no shell. See `src-tauri/capabilities/`,
  `src-tauri/src/bridge.rs` and `src-tauri/src/page_ipc.rs`; the permissions are tested against
  Tauri's mock runtime.
- **Each window gets only its own commands**, and all have a Content Security Policy without
  `unsafe-eval`.
- **Navigation is pinned.** The main window only goes to YouTube Music and Google sign-in; other
  links open in your browser.
- **Listen Together.** A session code is `OXI-` plus 52 characters (260 random bits). HKDF-SHA-384
  derives the key and a public topic id from it; every message is encrypted with AES-256-GCM,
  signed with the sender's ML-DSA-87 install key and protected against replay (also across
  restarts). There is no forward secrecy: a code that leaks later opens recorded traffic. Brokers and the
  network see an opaque topic id, sizes, timing and IP addresses, never the code, the songs or the
  people.
  Versions with 26-character codes (0.4.x and older) can't join these sessions, or the other way
  round: update every participant and start a new session.
- **Post-quantum, and where not.** Room messages use AES-256-GCM, HKDF-SHA-384 and ML-DSA-87
  signatures. MQTT brokers, update downloads and most services are reached with the
  X25519MLKEM768 hybrid TLS key exchange only; a few third-party sites still need classical TLS.
  Updates and the official plugin registry need both a minisign (Ed25519) and an SLH-DSA-SHA2-256s
  signature. Oxitune is **not** quantum-resistant end to end: server certificates are classical,
  the YouTube Music page uses the system webview's own TLS, the phone remote is plain HTTP on your
  network, a registry you allow as classical-only is signed with minisign alone, build attestations
  are classical, and the first update from 0.4.x is still checked with Ed25519 alone.
- **Phone remote.** Off by default. It listens on this PC's LAN address only (or every network if
  you choose), pairs through a token in the QR code that becomes a strict cookie, checks `Host` and
  `Origin`, limits failed attempts and offers nothing but playback control. It is plain HTTP:
  someone watching your network can copy the cookie and control playback until you regenerate
  the token. The app says so before turning it on.
- **Updates and builds.** Updates carry a minisign and an SLH-DSA
  signature, both required ([`docs/updates.md`](docs/updates.md)). Releases are built by GitHub Actions
  with actions pinned to commit hashes and dependency checks (`cargo deny`, `bun audit`) on every
  push.

Found a vulnerability? Report it [privately](https://github.com/7moons/Oxitune/security/advisories/new),
not in a public issue.

## Limits

- **Linux and Windows only.** There is no macOS build.
- **It is the YouTube Music website.** When YouTube changes its page, a feature that reads it can
  break until Oxitune catches up. You need a YouTube Music account, and Premium for what Premium
  gives on the web.
- **Listen Together's code is the secret.** Anyone with it can read along and ask to join, so turn
  on join approval for codes shared widely. A removed member who kept the code can read until the
  session ends; start a new one to cut them off. A code that leaks later also opens traffic recorded
  from that session (no forward secrecy). A first-time guest trusts the first host that
  answers, after which the host's key is pinned.
- **Lyrics** are as good as their providers. Translation and romanization go through Google
  Translate and are off by default.
- **Windows** installers are not code-signed yet, and memory on WebView2 has not been measured.
- **Linux rendering.** Oxitune turns off WebKitGTK's DMA-BUF renderer, which made every window
  flicker on older GPUs. On a recent GPU, `WEBKIT_DISABLE_DMABUF_RENDERER=0` turns it back on.

## Development

Prerequisites: Rust (stable), [Bun](https://bun.sh), and on Linux WebKitGTK 4.1 with its
companions:

| Distribution | Command |
| --- | --- |
| Arch, Manjaro | `sudo pacman -S webkit2gtk-4.1 libappindicator-gtk3 base-devel alsa-lib` |
| Debian, Ubuntu | `sudo apt install libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev libasound2-dev build-essential` |
| Fedora | `sudo dnf install webkit2gtk4.1-devel libappindicator-gtk3-devel librsvg2-devel alsa-lib-devel` |

```sh
bun install
bun run tauri dev                          # run it, with the injected script rebuilt first
bun run tauri build                        # installers in src-tauri/target/release/bundle/

bun run typecheck && bun test              # frontend, well under a second
cd src-tauri
cargo test                                 # backend, about ten seconds
cargo clippy --all-targets -- -D warnings
cargo deny check                           # advisories, licenses, sources
```

<details>
<summary>Layout</summary>

```
src-tauri/src/
  lib.rs                 app setup, main window, plugins and windows wiring
  page_ipc.rs, bridge.rs what the YouTube Music page may see and call
  commands.rs            companion-window commands
  windows.rs             companion windows, created on demand
  nav_policy.rs          where the main window may go
  plugins/               manifests, registries, installs, storage, network
  sync_room.rs, p2p_sync.rs, sync_crypto.rs   Listen Together
  crypto/                every algorithm and TLS choice
  remote_server.rs       phone remote (axum, WebSocket)
  lyrics/                providers, cache, offsets
  mpris.rs, thumbbar.rs, discord_rpc.rs, tray.rs, shortcuts.rs
src/
  preload/               injected into music.youtube.com, bundled as one IIFE
  plugins/               built-in plugins, each with a manifest
  ui/                    settings, library, mini player, Listen Together, offline
  remote/                the phone app
schemas/                 remote and lyrics wire formats
pages/join/              the Listen Together invite page (GitHub Pages)
docs/                    plugin API, update hosting
```

</details>

<details>
<summary>Releasing</summary>

1. `bun scripts/versions.ts set <version>` keeps `package.json`, `Cargo.toml` and
   `tauri.conf.json` in step; CI checks them against the tag.
2. Commit, tag `v<version>` and push the tag. `.github/workflows/release.yml` builds the Linux and
   Windows installers, signs the updater files and opens a **draft** release.
3. Add the post-quantum signature offline ([`docs/updates.md`](docs/updates.md#releasing)); the
   release workflow builds nothing until both production public keys are set.
4. Publish the draft. `.github/workflows/pages.yml` copies its update files to GitHub Pages, where
   installed copies find them ([`docs/updates.md`](docs/updates.md)).

Secrets: `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. The public key (ID
`A721E1BF70C34591`) is in `src-tauri/tauri.conf.json`; replacing the pair makes every installed
copy reject future updates.

</details>

Built on [Tauri](https://tauri.app), [souvlaki](https://github.com/Sinono3/souvlaki) (media
controls), [rumqttc](https://github.com/bytebeamio/rumqttc) (MQTT), [ring](https://github.com/briansmith/ring)
(cryptography), [axum](https://github.com/tokio-rs/axum) (phone remote),
[lofty](https://github.com/Serial-ATA/lofty-rs) (tags) and [Vite](https://vite.dev).

## Contributing

Bug reports are most useful with the logs from Settings → System → Open logs folder and the song
or page where it happened. Pull requests need `bun run typecheck`, `bun test`, `cargo test` and
`cargo clippy --all-targets -- -D warnings` to pass, and a test for what they change: a fix comes
with a test that fails without it. By contributing you agree that your contribution is licensed
under GPL-3.0-only.

## Legal

- **No affiliation.** Oxitune is an independent open source project, not affiliated with, endorsed
  by or sponsored by Google LLC, YouTube, Discord or any lyrics provider. "YouTube" and "YouTube
  Music" are trademarks of Google LLC, named only to say what the app works with.
- **Content.** Documentation screenshots show the app running and may include third-party
  artwork, lyrics and interface elements belonging to their respective owners. No music or
  video files, or Google or YouTube source code, are bundled. Oxitune shows the official music.youtube.com
  website, which you sign in to with your own account; playback, streams and any protection on
  them are handled by YouTube in that page.
- **No circumvention.** Oxitune contains no code that decrypts, bypasses or modifies a technical
  protection measure (DRM, stream ciphers or signatures), and none that fetches or decodes
  YouTube media streams. Saving songs exists only as an optional plugin that hands a song id to
  [yt-dlp](https://github.com/yt-dlp/yt-dlp), a separate program the user chooses to install.
  Plugins are separate works and the responsibility of their authors and users.
- **Your responsibility.** Use Oxitune in line with YouTube's Terms of Service and the laws of
  your country.
- **Notices.** If you believe something here infringes your rights, open an issue or contact the
  [7moons](https://github.com/7moons) maintainers first, so it can be reviewed and fixed quickly.

## License

[GPL-3.0-only](LICENSE). Copyright © 2026 7moons and contributors.

Plugins in [7moons/oxitune-plugins](https://github.com/7moons/oxitune-plugins) are licensed
separately under MIT.
