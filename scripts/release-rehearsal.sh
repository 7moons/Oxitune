#!/usr/bin/env bash
# The whole release process with throwaway keys: nothing is published and no
# production key is involved. Needs docker, bun, jq and cargo.
#
#   scripts/release-rehearsal.sh [path to an oxitune-plugins checkout]
#
# Installers are random files: this rehearses signing and verification, not
# building. With a registry checkout it also builds, signs and verifies that.
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
registry=${1:+$(cd "$1" && pwd)}
image=alpine:3.22@sha256:49340b346798875b5592e5d420241f2f9cfba5f47e62ebb1446a1b34734e898f
version=$(jq -r .version "$repo/package.json")
out=$(mktemp -d)
trap 'rm -rf -- "$out"' EXIT
mkdir "$out/rel" "$out/registry"
if [ -n "$registry" ]; then
  (cd "$registry" && bun scripts/build-index.ts > /dev/null)
  cp "$registry"/dist/* "$out/registry/"
fi

# Everything that needs the keys, in one container; they never leave it.
inside() {
  docker run --rm -i -v "$repo/scripts:/s:ro" -v "$out:/o" ${registry:+-v "$registry/scripts:/r:ro"} \
    -e VERSION="$version" -e OWNER="$(id -u):$(id -g)" "$image" sh -euc \
    'apk add -q bash coreutils jq minisign openssl >/dev/null; bash -euo pipefail -s; chown -R "$OWNER" /o'
}

inside <<'IN'
k=/tmp/keys; mkdir $k; cd /o/rel
export PQ_SIGN_NO_PASSPHRASE=1
printf '\n\n' | minisign -G -W -f -p /o/rel/minisign.pub -s $k/minisign.key > /dev/null
bash /s/pq-sign.sh keygen $k/update.pem > /o/rel/update.pub
bash /s/pq-sign.sh keygen $k/official.pem > /o/registry/official.pub
printf 'pub const UPDATE_PQ_KEYS: &[&str] = &["%s"];\npub const OFFICIAL_PQ_KEYS: &[&str] = &["%s"];\n' \
  "$(cat update.pub)" "$(cat /o/registry/official.pub)" > /o/software.rs
jq -n --arg k "$(base64 -w0 minisign.pub)" '{plugins: {updater: {pubkey: $k}}}' > /o/tauri.conf.json

platforms='{}'
for pair in "linux-x86_64 Oxitune_${VERSION}_amd64.AppImage" "windows-x86_64 Oxitune_${VERSION}_x64-setup.exe"; do
  read -r platform file <<< "$pair"
  head -c 2097152 /dev/urandom > "$file"
  minisign -S -s $k/minisign.key -m "$file" > /dev/null
  platforms=$(jq -c --arg p "$platform" --arg s "$(base64 -w0 "$file.minisig")" \
    --arg u "https://github.com/example/releases/download/v$VERSION/$file" '.[$p] = {url: $u, signature: $s}' <<< "$platforms")
done
jq -n --arg v "$VERSION" --argjson p "$platforms" '{version: $v, notes: "rehearsal", platforms: $p}' > latest.json

bash /s/pq-sign.sh gate /o/software.rs
bash /s/pq-sign.sh release $k/update.pem latest.json . 
bash /s/pq-sign.sh verify latest.json . /o/software.rs /o/tauri.conf.json 30
bash /s/pq-sign.sh refresh $k/update.pem latest.json . /o/software.rs /o/tauri.conf.json

if [ -f /o/registry/index.json ]; then
  cd /o/registry
  minisign -S -s $k/minisign.key -m index.json > /dev/null
  bash /s/pq-sign.sh registry $k/official.pem index.json
  bash /r/verify-registry.sh . /o/rel/minisign.pub official.pub 0
  printf '%s %s\n' "$(tail -n 1 /o/rel/minisign.pub)" "$(cat official.pub)" > key.txt
fi
IN

# The Pages step: rewrite the URLs; the signatures must still verify.
bun "$repo/scripts/update-manifest.ts" "$out/rel/latest.json" https://example.github.io/Oxitune "v$version" "$out/pages" > /dev/null
cp "$out/pages/latest.json" "$out/rel/latest.json"
inside <<'IN'
bash /s/pq-sign.sh verify /o/rel/latest.json /o/rel /o/software.rs /o/tauri.conf.json 30
IN

# And as the app does it.
export OXITUNE_REHEARSAL_DIR="$out/rel" OXITUNE_REGISTRY_DIR="$out/registry"
filter=rehearsal_release
[ -z "$registry" ] || filter=rehearsal_
(cd "$repo/src-tauri" && cargo test --locked --lib "$filter" -- --ignored --nocapture)
echo "release rehearsal passed for $version"
