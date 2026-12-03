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

Also seen, cause not established, check by hand: after a pause under the new
host, clicking the play button (host and guest) and MPRIS `Play` did not
resume, while the space key on the host resumed both. A "hand over" dialog left
open while that listener dropped did nothing when confirmed, with no message.

**Not verified:** everything under "Windows"; two physical machines (LAN
through real firewalls, sound, drift); a real 0.4.x build against 0.5.0; an
actual in-app update from an installed build (needs the production keys).
