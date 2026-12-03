#!/usr/bin/env bash
# Tests scripts/pq-sign.sh end to end with throwaway keys. Needs OpenSSL 3.5+,
# jq, minisign and expect (CI runs it in an Alpine container).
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

# Refresh: the same release, signed again, only from a state that verifies.
cp unsigned.json m.json; sign release update.pem m.json . 0
expect fail "refresh with a key the app doesn't trust" sign refresh other.pem m.json . software.rs conf.json
cp unsigned.json m.json; sign release update.pem m.json . 0
before=$(jq -r '.release | fromjson | .platforms | tojson' m.json)
expect ok "refresh of expired information" sign refresh update.pem m.json . software.rs conf.json
expect ok "refreshed information is current" verify m.json 179
[ "$(jq -r '.release | fromjson | .platforms | tojson' m.json)" = "$before" ] || expect ok "refresh keeps the files" false
printf 'installeR\n' > app.bin
expect fail "refresh after the installer changed" sign refresh update.pem m.json . software.rs conf.json
printf 'installer\n' > app.bin
expect fail "refresh of unsigned information" sign refresh update.pem unsigned.json . software.rs conf.json
expect fail "longer than the app accepts" sign release update.pem m.json . 401

# Regression: a native jq.exe (Windows) ends lines with CRLF.
mkdir crlf
cat > crlf/jq <<'EOF'
#!/usr/bin/env bash
set -o pipefail
# A literal CR: not every sed knows \r in a replacement.
"$REAL_JQ" "$@" | sed "s/\$/$(printf '\r')/"
EOF
chmod +x crlf/jq
real_jq=$(command -v jq)
crlf() { REAL_JQ="$real_jq" PATH="$work/crlf:$PATH" bash "$here/pq-sign.sh" "$@"; }
cp unsigned.json m.json
expect ok "signing with a CRLF jq" crlf release update.pem m.json .
expect ok "verifying with a CRLF jq" crlf verify m.json . software.rs conf.json

# A passphrase-protected key, typed at a terminal.
phrase='correct horse battery staple'
cat > typed.exp <<EXP
set timeout 60
spawn -noecho bash $here/pq-sign.sh {*}\$argv
expect {
  -re "(?i)(pass ?phrase|password)\[^\n\]*:" { send "$phrase\r"; exp_continue }
  eof
}
exit [lindex [wait] 3]
EXP
typed() { env -u PQ_SIGN_NO_PASSPHRASE expect typed.exp "$@"; }
typed keygen locked.pem > typed.log
locked=$(grep -o 'slh-dsa-sha2-256s:[A-Za-z0-9+/=]*' typed.log)
expect ok "the private key is encrypted" grep -q 'BEGIN ENCRYPTED PRIVATE KEY' locked.pem
expect fail "no plaintext key" grep -q 'BEGIN PRIVATE KEY' locked.pem
expect fail "the passphrase is not echoed" grep -q "$phrase" typed.log
expect ok "scrypt protects it" sh -c 'openssl asn1parse -in locked.pem | grep -qi scrypt'
expect ok "only the owner reads it" test "$(stat -c %a locked.pem)" = 600
expect fail "no partial file stays" sh -c 'ls locked.pem.partial.*'
source_file "\"$locked\"" "\"$official\""
cp unsigned.json m.json
expect ok "signing with a typed passphrase" typed release locked.pem m.json .
expect ok "and it verifies" verify m.json
ln -s /nonexistent link.pem; expect fail "keygen refuses a symlink" sign keygen link.pem

printf '{"format":1,"sequence":1,"expires":9999999999,"plugins":[]}' > index.json
expect ok "registry signing" sign registry official.pem index.json
printf '{"format":1,"plugins":[]}' > index.json
expect fail "registry index without sequence and expires" sign registry official.pem index.json

[ "$failures" = 0 ] || exit 1
echo "pq-sign tests passed"
