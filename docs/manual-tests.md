# Manual tests: Windows and two machines

CI and unit tests don't cover what is below. Run it before a release that
changes Listen Together or update signing, and record who ran it, on which
versions, with the result. A step nobody ran is **not verified**.

## Windows

In a checkout on Windows (Rust stable, bun):

```sh
bun install --frozen-lockfile
bun test && bun run typecheck
cd src-tauri && cargo test --locked
```

In an installed build:

1. Start, sign in, play a song; restart. The Listen Together identity stays the
   same (a member rejoining an approved room is not asked again).
2. Create a session: the whole 56-character code is visible, **Copy** puts all
   of it on the clipboard, pasting it on another PC joins.
3. Open an invite link (`oxitune://`): the app joins that session.
4. Paste a 26-character code from 0.4.x: the app says it is from an older version.
5. Check for updates against a test manifest with a wrong `release_signature`:
   nothing is installed.
6. Install a plugin from the official registry, then uninstall it.
7. Settings: turn the phone remote on; a warning about unencrypted HTTP appears,
   Cancel leaves it off (also after reopening Settings), Turn on enables it.
8. Add a registry with a minisign key only: it asks first. A classical registry
   stored by 0.4.x shows as blocked until allowed.
9. Open an invite link while the app is closed and again while it runs.

## Two machines on one network

A and B on the same subnet, both on the new version, UDP 47863 and the app
allowed through both firewalls.

| # | Step | Expected |
|---|------|----------|
| 1 | A creates a LAN session, B joins with the code | B appears at A within 10 s |
| 2 | `tcpdump -n udp port 47863` while A hosts | datagrams under 200 bytes, no fragments, no code or names |
| 3 | Play, pause, seek, skip on A | B follows; drift under 1 s |
| 4 | Queue 20 songs from B | queue matches on both |
| 5 | Disconnect B's network for 20 s, reconnect | B rejoins; nothing old is replayed |
| 6 | Restart A's app and host again | B must use the new code |
| 6a | Restart B's app and rejoin within a minute | B catches up; no old command replays |
| 7 | B joins with approval on; A rejects, then approves a second try | B is told both times |
| 8 | A removes B | B leaves and can't rejoin with the same identity |
| 9 | A third machine on 0.4.x types the new code | refused, nothing shown to A or B |
| 10 | Repeat 1 and 3 with MQTT (different networks) | same results |
| 11 | A hands the host role to B (and A closes) | playback continues under the new host |
| 12 | 3+ machines playing for 15 min | drift stays under 1 s; note CPU and memory |

## Last run

0.5.0, before release: two debug builds on one Linux machine, separate
profiles, virtual displays, no audio device. They met over the public MQTT
brokers, because the machine's firewall (firewalld, `public` zone) drops UDP
47863.

| Check | Result |
|-------|--------|
| Host, copy code, join by invite link (app running and app closed) | passed |
| Play, pause, seek, next from the host | followed |
| Restart the guest and rejoin | passed |
| Broker stopped answering | guest rejoined through the other broker |
| Hand over the host role; controls from the new host | passed |
| Kill the host process | the guest took over the room |
| Traffic with one guest | host about 17 kB/s up (two brokers), guest 9 kB/s down |
| Drift while playing | **failed**: the guest stayed 0.1 to 2.0 s ahead and did not converge |

On drift: the host played in real time and the variation was all on the guest,
while it was correcting at 0.9x. The cause is not established (no audio device
is one candidate). The playback sync logic is the same as in 0.4.x. Repeat on
real hardware with sound before releasing.

The LAN path was tested separately, in a network namespace without a firewall,
with `load_full_room_over_lan` (`src-tauri/src/sync_room.rs`): 15 guests found
the host and joined, the 17th member was refused, every update reached everyone
(mean 36 ms, worst 170 ms), about 210 kB/s on the wire for the whole room.

After that run, in the code (not yet repeated with two app instances):

- The guest now measures the host's clock through the heartbeats, corrects any
  offset above 80 ms (was 250 ms), and seeks if a catch-up has no effect.
- `PlayerBridge` play and pause call YouTube's player instead of clicking its
  button. Seen before: after a pause under a new host, the play button and
  MPRIS `Play` did not resume, while the space key did. **Check by hand**,
  including the button on the page itself, which is YouTube's own.
- A hand-over to a silent or departed listener is refused with a message.

Measure drift only with an audio device or a null sink: without one, each
playback rate change loses 50 to 230 ms in WebKitGTK.

Real-player simulation of the drift change (two YouTube Music pages running the
real controller, messages relayed with 40 ms latency and 20 ms jitter, virtual
display, null audio sink, two 95 s runs each, old and new alternated):

| Per segment (start, seek, play, seek) | Old | New |
|---------------------------------------|-----|-----|
| Mean of the settled median offsets | 173 ms | 112 ms |
| Segments that got under 100 ms | 2 of 8 | 7 of 8 |

**Under 100 ms is not held reliably.** Under higher machine load the offset also
jumped to about 1 s for several seconds with both controllers. This does not
replace a run on two machines with sound.

### Windows 11, one machine (2026-12-03)

Checkout of 0.5.0 before release: `bun test` (374 passed), typecheck,
`cargo test --locked` (411 passed), clippy with `-D warnings`, `cargo deny`
and `bun audit` passed. The ignored live TLS and broker tests passed.
`load_full_room_over_lan` ran on the real network interface: 15 guests joined,
the 17th member was refused, mean fan-out 16 ms, worst 31 ms.

Then up to three debug builds of the app on a desktop that was never shown,
with separate profiles, **audio muted** (`--mute-audio`) and YouTube Music not
signed in. The build was changed for the run: its own data folder, no single
instance, tray, autostart or global shortcuts. Driven through DevTools.

| Check | Result |
|-------|--------|
| Whole 56-character code visible, **Copy** passes all of it to the clipboard API | passed |
| Join by code over the LAN | passed |
| Identity unchanged after a restart, approved member not asked again | passed |
| Old-length code | refused as from an older version |
| Approval: reject, then approve | passed |
| Remove a member, who then tries to rejoin | refused as banned |
| 20 songs queued by the guest | queue matched |
| Play, pause, seek, next song | followed |
| Hand over the host role; play and pause with the page's button on the new host | passed |
| Kill the host process | the remaining member took over |
| Drift over 100 s | median 2 ms, max 7 ms |
| Drift after a seek, and after a hand-over | about 12 to 25 ms |
| Guest pushed 0.6 s ahead | back within 80 ms in about 6 s |
| Official plugin install and update check without production keys | refused |
| Phone remote warning, then Cancel | stays off |
| Adding a registry with a minisign key only | asks first |

Drift here is between two players on one machine and one network, without an
audio device in the loop.

**Two player bars:** YouTube picks one per visitor, the old
`ytmusic-player-bar` or the new `ytmusic-miniplayer`. Run the controls on both
(fresh profiles until you get the other one; selectors are in
`src/preload/playerBar.ts`). Repeat and shuffle are disabled during ads.

Both bars checked on Windows on 2026-12-03, not signed in: next, previous, like
and dislike presses, repeat, shuffle, mute, volume, wheel volume, seek,
play/pause, song details from the page, themes and the picture-in-picture
button. New bar only: the player-bar tip, and a listener's clicks (room state
fed to the plugin in the page, no second machine). On the new bar YouTube
itself shows a curved slider value after a restart but plays a dragged value as
is, so the first wheel step then jumps in loudness.

**Not verified:** an installed build; opening `oxitune://` links on Windows; an
update with a wrong `release_signature`; installing a plugin with production
keys; a 0.4.x registry shown as blocked; two physical machines (LAN through real
firewalls, sound, drift); a real 0.4.x build against 0.5.0; an actual in-app
update from an installed build (needs the production keys).
