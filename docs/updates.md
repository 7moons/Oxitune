# How updates are served

The in-app updater (`plugins.updater` in `src-tauri/tauri.conf.json`) asks
`https://7moons.github.io/Oxitune/updates/latest.json`, served by GitHub
Pages.

`.github/workflows/pages.yml` mirrors the newest **published** release to
Pages whenever a release is published: it downloads the release's
`latest.json` (made by `release.yml` with `createUpdaterArtifacts`), copies
the files it lists into `/updates/<tag>/`, and publishes a `latest.json`
pointing at those copies (`scripts/update-manifest.ts`). Drafts and
pre-releases are never mirrored. The same Pages site serves the Listen
Together invite page (`pages/join/`).

Pages is only a mirror. Every update is checked by the app against two
signatures in `latest.json`, so neither Pages nor anyone else can slip in a
different file:

- **minisign** (Ed25519, updater key id `A721E1BF70C34591`) over each file;
- **SLH-DSA-SHA2-256s** (FIPS 205) over the signed `release`: product,
  version, issue and expiry times, and for every platform the file name,
  SHA-384 and size.

Both are required. A missing or wrong one refuses the update, and a build
without a production post-quantum key installs no updates at all; there is no
fallback to Ed25519 alone. The signed `release` also refuses an older or
expired release (rollback, freeze) and files from another release
(mix-and-match). The app remembers the highest version it has seen.

## Production keys (offline, once)

Two independent keys, neither ever in the repository, in CI or in a log:

| Key | Signs | Public line goes into |
|---|---|---|
| `UPDATE_PQ_KEY` | app releases | `UPDATE_PQ_KEYS` |
| `OFFICIAL_PQ_KEY` | the official plugin registry index | `OFFICIAL_PQ_KEYS` |

Both lists are in `src-tauri/src/crypto/software.rs`. On a machine with
OpenSSL 3.5 or newer, `jq` and no network:

```sh
umask 077
scripts/pq-sign.sh keygen /media/offline/UPDATE_PQ_KEY.pem
scripts/pq-sign.sh keygen /media/offline/OFFICIAL_PQ_KEY.pem
```

Each asks for a passphrase (use two different long ones) and prints the
`slh-dsa-sha2-256s:...` public line; `scripts/pq-sign.sh pubkey <key.pem>`
prints it again. Keep two copies of each key on separate offline media, store
the passphrases apart from them, and test that a copy opens. Only the public
lines leave that machine:

```rust
pub const UPDATE_PQ_KEYS: &[&str] = &["slh-dsa-sha2-256s:..."];
pub const OFFICIAL_PQ_KEYS: &[&str] = &["slh-dsa-sha2-256s:..."];
```

`release.yml` runs `scripts/pq-sign.sh gate` first and builds nothing while
either list is empty, malformed or shared.

## Releasing

1. `bun scripts/versions.ts set <version>`, commit, push a `v<version>` tag.
2. `release.yml` builds the installers, signs them with minisign and leaves a
   **draft** release. Nothing is published from CI.
3. Download the draft's installers and `latest.json` into one folder:
   `gh release download v<version> --dir rel`.
4. Check the build provenance of each installer:
   `gh attestation verify rel/<file> --repo 7moons/Oxitune`.
5. Move `rel` to the offline machine and run
   `scripts/pq-sign.sh release UPDATE_PQ_KEY.pem rel/latest.json rel`
   (valid 180 days; a fourth argument changes that).
6. `scripts/pq-sign.sh verify rel/latest.json rel src-tauri/src/crypto/software.rs src-tauri/tauri.conf.json`
   with the tag checked out (needs `minisign`).
7. `gh release upload v<version> rel/latest.json --clobber`, then publish the
   draft on GitHub. `pages.yml` verifies both signatures again and puts the
   update on Pages; if either fails, nothing is deployed.

To re-publish by hand: Actions → pages → Run workflow.

## Expiry

The signed `release` expires (180 days by default); after that clients refuse
it, even if nothing changed. The weekly `pages` run fails once fewer than 30
days are left. Renew with steps 3, 5, 6 and 7 for the newest release, then run
`pages` by hand.

## Rotating and revoking keys

Apps trust the keys built into them; any one key in a list may verify.

- **Rotate:** add the new public line next to the old one and release, signed
  with the **old** key. Later releases are signed with the new key. Remove the
  old line once the installed copies you care about have passed through a
  release that lists both; older ones must be reinstalled by hand.
- **Revoke (key lost or stolen):** remove the line and add a new one. Installed
  copies still trust the old key until they update, and they can't verify an
  update signed only with the new one: announce it and have users reinstall
  from the GitHub release. A stolen key alone is not enough to push an update,
  the minisign key and the download channel are also needed. Replace both if
  both may be exposed.

Create a spare second key early and list it from the first release if losing
the only key would be unacceptable.

## Moving from versions without the post-quantum check

Apps up to 0.4.1 check minisign only and ignore the new fields, so the first
post-quantum release reaches them protected by Ed25519 alone. From that
version on both signatures are required. Users who want to avoid that one step
can download the installer and verify it with `gh attestation verify` or
`pq-sign.sh verify`.

## Limits

GitHub Pages sites are limited to 1 GB and ~100 GB of traffic a month (soft).
Only the newest release is mirrored (~130 MB with the Linux AppImage). If
traffic ever gets close, point the manifest at the release files directly.
