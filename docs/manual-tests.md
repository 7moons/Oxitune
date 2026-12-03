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
| 7 | B joins with approval on; A rejects, then approves a second try | B is told both times |
| 8 | A removes B | B leaves and can't rejoin with the same identity |
| 9 | A third machine on 0.4.x types the new code | refused, nothing shown to A or B |
| 10 | Repeat 1 and 3 with MQTT (different networks) | same results |
