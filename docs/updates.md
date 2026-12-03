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
(mix-and-match). The app remembers the highest version and the latest signing
time it has seen: an earlier signing of the same release is refused, and a
computer clock set back before that time can't revive expired information.

## Production keys (offline, once)

Two independent keys, neither ever in the repository, in CI or in a log:

| Key | Signs | Public line goes into |
|---|---|---|
| `UPDATE_PQ_KEY` | app releases | `UPDATE_PQ_KEYS` |
| `OFFICIAL_PQ_KEY` | the official plugin registry index | `OFFICIAL_PQ_KEYS` |

### Prepare the offline machine

A live system booted from USB, with the network off for the whole session, is
enough. It needs `bash`, `jq`, `base64` and OpenSSL **3.5 or newer**.

1. On the online machine, note the script's hash:
   `git show <reviewed commit>:scripts/pq-sign.sh | sha256sum`.
2. Copy `scripts/pq-sign.sh` to the offline machine and compare
   `sha256sum pq-sign.sh` with that value.
3. `openssl version` and `openssl list -signature-algorithms | grep SLH-DSA-SHA2-256s`.
4. Mount two encrypted drives (LUKS with ext4; FAT ignores file permissions).
5. `swapoff -a`, so nothing in memory reaches a disk.

### Generate

```sh
bash pq-sign.sh keygen /media/offline-a/UPDATE_PQ_KEY.pem
bash pq-sign.sh keygen /media/offline-a/OFFICIAL_PQ_KEY.pem
```

Type a passphrase at openssl's prompt (and again to confirm), a different one
for each key, at least six random words. Never pass it as an argument or an
environment variable, and don't set `PQ_SIGN_NO_PASSPHRASE`. `keygen` then asks
for nothing else, refuses to overwrite a file, writes it readable by you only
(encrypted with scrypt and AES-256; no unencrypted file is ever written) and
prints the public `slh-dsa-sha2-256s:...` line. Save both public lines.

### Back up and test the backup

```sh
cp /media/offline-a/*_PQ_KEY.pem /media/offline-b/
bash pq-sign.sh pubkey /media/offline-b/UPDATE_PQ_KEY.pem     # asks the passphrase
bash pq-sign.sh pubkey /media/offline-b/OFFICIAL_PQ_KEY.pem
```

Each line must equal the one printed by `keygen`. Store the drives in two
places and the passphrases apart from the drives. There is no recovery: a lost
passphrase or both copies lost means rotating to a new key (below). Repeat the
`pubkey` check once a year.

### Put only the public lines in the app

Back on the online machine, in `src-tauri/src/crypto/software.rs`:

```rust
pub const UPDATE_PQ_KEYS: &[&str] = &["slh-dsa-sha2-256s:..."];
pub const OFFICIAL_PQ_KEYS: &[&str] = &["slh-dsa-sha2-256s:..."];
```

```sh
bash scripts/pq-sign.sh gate src-tauri/src/crypto/software.rs
cd src-tauri && cargo test --locked configured_production_keys
git diff            # two public lines, nothing else
git grep -nI 'PRIVATE KEY' -- . ':!docs' ':!scripts'   # prints nothing
```

`release.yml` runs `gate` first and builds nothing while either list is empty,
malformed or shared.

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

`scripts/release-rehearsal.sh [oxitune-plugins checkout]` runs all of the above
with throwaway keys (docker, bun, cargo) and checks the result with the app's
own code. Run it before the first release with new keys or a changed script.

## Expiry and refreshing

The signed `release` expires (180 days by default, 400 at most); after that
clients refuse it, even if nothing changed. The weekly `pages` run fails once
fewer than 30 days are left. Renew the newest release **without building it
again**:

```sh
gh release download v<version> --dir rel                         # online
bash scripts/pq-sign.sh refresh UPDATE_PQ_KEY.pem rel/latest.json rel \
  src-tauri/src/crypto/software.rs src-tauri/tauri.conf.json      # offline, tag checked out
gh release upload v<version> rel/latest.json --clobber           # online
gh workflow run pages.yml
```

`refresh` signs only what verifies now (expired is fine) and whose files are
unchanged, with a later issue and expiry time. Check the attestations of the
downloaded installers as when releasing. Expiry is never extended any other
way, and the app has no switch that accepts expired information.

What a client does:

| Situation | Result |
|---|---|
| No new version for months, refreshed in time | "up to date" |
| No new version, not refreshed | an "expired" error until it is |
| Started after a long time unused | fetches the current information; no stored copy is trusted |
| Offline | a network error; nothing changes |
| Clock far ahead | "expired" |
| Clock behind by more than a day | "implausible release dates" |
| Clock set back to revive old information | refused once anything signed later was seen |
| Server repeats an old, validly signed answer | refused once a later one was seen; until then, bounded by its expiry |

A first-ever check has nothing to compare with: there, expiry is the only
protection against a frozen answer.

## Withdrawing a bad release

Fix forward: ship the previous good code under a **higher** version. Apps never
accept a lower one, and nothing here may be undone by dropping a signature or a
key.

1. Mark the bad release as pre-release (or draft) on GitHub and run `pages`:
   Pages mirrors the previous published release again, so nobody new gets it.
2. Run `refresh` for that previous release. Apps that already installed the bad
   one then report "up to date"; apps that saw it without installing report
   "older than a release already seen" until step 3.
3. Release the fix with the next version number.

If the bad release is 0.5.0 itself, step 2 doesn't exist (0.4.1 has no signed
`release`): 0.5.0 apps report an error and install nothing; 0.4.x apps stay
where they are. Anyone going back to 0.4.1 installs it by hand and must know it
checks Ed25519 only.

## Rotating and revoking keys

Apps trust the keys built into them; any one key in a list may verify.

- **Rotate:** generate the new key as above, add its public line next to the old
  one and release, signed with the **old** key. Sign later releases with the
  new key. Remove the old line once the installed copies you care about have
  passed through a release that lists both; older ones are reinstalled by hand.
- **Revoke (key lost or stolen):** remove the line and add a new one. Installed
  copies still trust the old key until they update, and they can't verify an
  update signed only with the new one: announce it and have users reinstall
  from the GitHub release. A stolen SLH-DSA key alone can't push an update (the
  minisign key and the download channel are needed too). If both may be
  exposed, replace both and unpublish what you can't vouch for.
- **The registry key** rotates the same way (`OFFICIAL_PQ_KEYS`), with the
  registry signing `index.json` with the old key until most apps list both.

Creating a spare key for each list early, and listing it from the first
release, lets you rotate after losing the active one.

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
