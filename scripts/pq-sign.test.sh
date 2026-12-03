#!/usr/bin/env bash
# Tests scripts/pq-sign.sh end to end with throwaway keys. Needs OpenSSL 3.5+,
# jq and minisign (CI runs it in an Alpine container).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT
cd "$work"
export PQ_SIGN_NO_PASSPHRASE=1
sign() { bash "$here/pq-sign.sh" "$@"; }
failures=0
expect() { # expect ok|fail <what> <command...>
  local want="$1" what="$2" got=ok
  shift 2
  "$@" > /dev/null 2>&1 || got=fail
  [ "$got" = "$want" ] || { echo "FAIL: $what (expected $want, got $got)"; failures=$((failures + 1)); }
}
source_file() { # source_file <update keys> <official keys>
  printf 'pub const UPDATE_PQ_KEYS: &[&str] = &[%s];\npub const OFFICIAL_PQ_KEYS: &[&str] = &[%s];\n' "$1" "$2" > software.rs
}

update=$(sign keygen update.pem)
official=$(sign keygen official.pem)
other=$(sign keygen other.pem)
expect fail "keygen never overwrites" sign keygen update.pem

source_file "" ""; expect fail "gate without keys" sign gate software.rs
source_file "\"$update\"" ""; expect fail "gate without the registry key" sign gate software.rs
source_file "\"$update\"" "\"$update\""; expect fail "gate with one key for both" sign gate software.rs
source_file "\"slh-dsa-sha2-256s:AAAA\"" "\"$official\""; expect fail "gate with a malformed key" sign gate software.rs
source_file "\"$update\"" "\"$official\""; expect ok "gate with both keys" sign gate software.rs

minisign -GW -p minisign.pub -s minisign.key > /dev/null
printf 'installer\n' > app.bin
minisign -S -s minisign.key -m app.bin -x app.minisig > /dev/null
jq -n --arg k "$(base64 -w0 minisign.pub)" '{plugins: {updater: {pubkey: $k}}}' > conf.json
jq -n --arg s "$(base64 -w0 app.minisig)" \
  '{version: "2.0.0", platforms: {"linux-x86_64": {url: "https://example.com/v2/app.bin", signature: $s}}}' > latest.json
cp latest.json unsigned.json
verify() { sign verify "${1:-latest.json}" . software.rs conf.json "${2:-0}"; }

expect fail "no post-quantum signature" verify
sign release update.pem latest.json .
expect ok "both signatures" verify
expect fail "expires too soon" verify latest.json 181
jq 'del(.release_signature)' latest.json > m.json; expect fail "signature removed" verify m.json
jq '.release |= sub("2.0.0"; "3.0.0") | .version = "3.0.0"' latest.json > m.json; expect fail "release edited" verify m.json
jq '.version = "3.0.0"' latest.json > m.json; expect fail "version differs from the signed one" verify m.json
jq '.platforms["windows-x86_64"] = .platforms["linux-x86_64"]' latest.json > m.json; expect fail "platform added" verify m.json
jq '.platforms["linux-x86_64"].signature = ""' latest.json > m.json; expect fail "no minisign signature" verify m.json
source_file "\"$other\"" "\"$official\""; expect fail "another key" verify
source_file "\"$other\", \"$update\"" "\"$official\""; expect ok "rotation: one of two keys" verify
printf 'installeR\n' > app.bin; expect fail "installer changed" verify
printf 'installer\n' > app.bin
cp unsigned.json m.json; sign release other.pem m.json .; source_file "\"$update\"" "\"$official\""
expect fail "signed by an unknown key" verify m.json
cp unsigned.json m.json; sign release update.pem m.json . 0; expect fail "already expired" verify m.json

printf '{"format":1,"sequence":1,"expires":9999999999,"plugins":[]}' > index.json
expect ok "registry signing" sign registry official.pem index.json
printf '{"format":1,"plugins":[]}' > index.json
expect fail "registry index without sequence and expires" sign registry official.pem index.json

[ "$failures" = 0 ] || exit 1
echo "pq-sign tests passed"
