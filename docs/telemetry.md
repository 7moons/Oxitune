# Telemetry

Off by default. **Settings → System → Send anonymous usage data** turns it on,
and the same row shows the exact request before you do.

## What is sent

At most one event a day (UTC) to the project's self-hosted
[Umami](https://umami.is): `POST https://oxitune.7moons.dev/_u/api/send`.

| Field | Example | |
|---|---|---|
| `version` | `0.5.0` | Oxitune version, also part of the `User-Agent` |
| `os` | `windows` | also part of the `User-Agent` |
| `arch` | `x86_64` | processor type, also part of the `User-Agent` |
| `language` | `pl` | interface language, `en` or `pl` |

The rest is fixed: the website id, `hostname` `oxitune-app`, `url` `/app`, the
event name `app-start`.

No identifier, no account, nothing about what you play, search or install.

## What the server sees

Like any request, it arrives from your IP address, through Cloudflare. Umami
derives the country from it and a visitor hash that rotates, and does not store
the address. Cloudflare's own handling of the address follows its policy.

## Behaviour

- First check 20 s after start, then every 6 hours. The setting is read every
  time, so turning it off needs no restart.
- The day of the last report is kept in `telemetry_day` next to `config.json`.
- TLS with post-quantum key exchange only, no redirects, 15 s timeout.
- A failed request is logged and tried again at the next check.
- Importing a settings file never changes this setting.

Code: [src-tauri/src/telemetry.rs](../src-tauri/src/telemetry.rs).

## Turning it on for a release (maintainers)

`WEBSITE_ID` in `telemetry.rs` is empty, so builds send nothing even with the
setting on. To enable:

1. Enable Umami on the VPS (7moons.dev repository, README, "Analytics").
2. Add a website named "Oxitune app", domain `oxitune-app`.
3. Put its id into `WEBSITE_ID`, build, and turn the setting on once.
4. Check that the event shows up in Umami. Umami silently drops requests it
   takes for bots, so a `200` answer alone is not proof.

Adding a field means updating this file, the Settings text, the website FAQ and
`test_the_payload_carries_exactly_what_is_documented`.
