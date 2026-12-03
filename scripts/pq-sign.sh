#!/usr/bin/env bash
# SLH-DSA-SHA2-256s (FIPS 205) signing for app updates and plugin registries.
# Needs OpenSSL 3.5 or newer (and jq). Keep private keys offline.
#
#   pq-sign.sh keygen <private.pem>     new key, passphrase-protected (scrypt, AES-256);
#                                       prints the public key line
#   pq-sign.sh pubkey <private.pem>
#   pq-sign.sh release <private.pem> <latest.json> <dir with the installers> [days valid, 180]
#                                       adds the signed "release" to latest.json
#   pq-sign.sh refresh <private.pem> <latest.json> <dir> <software.rs> <tauri.conf.json> [days, 180]
#                                       signs the same release again with a later expiry, only
#                                       if it verifies now (expired is fine) and no file changed
#   pq-sign.sh registry <private.pem> <index.json>        writes <index.json>.slhdsa
#   pq-sign.sh verify <latest.json> <dir> <software.rs> <tauri.conf.json> [min days left]
#                                       both signatures of every platform (needs minisign)
#   pq-sign.sh gate <software.rs>       fails unless both production public keys are set
#
# Passphrases are only ever typed at openssl's own prompt: never an argument,
# an environment variable or a file.
# PQ_SIGN_NO_PASSPHRASE=1 makes keygen write an unencrypted key (tests only).
set -euo pipefail
ulimit -c 0 # no core dumps with key material

die() { echo "pq-sign: $*" >&2; exit 1; }
# A native jq.exe (Windows) ends lines with CRLF, and `read` and $(...) keep
# the \r: file names then match nothing.
jq() { command jq "$@" | tr -d '\r'; }

PREFIX='slh-dsa-sha2-256s:'
UPDATE_CONTEXT=oxitune-update-v1
REGISTRY_CONTEXT=oxitune-registry-v1

pubkey() {
  # The raw 64-byte public key is the tail of the DER encoding.
  printf '%s%s\n' "$PREFIX" "$(openssl pkey -in "$1" -pubout -outform DER | tail -c 64 | base64 -w0)"
}

# The keys listed in a `const NAME: &[&str]` of software.rs.
source_keys() {
  # From the declaration to the first "];", which may be on the same line.
  awk -v start="pub const $2: &[&str]" 'index($0, start) == 1 { on = 1 } on { print } on && /\];/ { exit }' "$1" \
    | grep -o "$PREFIX[A-Za-z0-9+/=]*" || true
}

# sign <context> <private.pem> <file> <signature out>
sign() {
  openssl pkeyutl -sign -rawin -inkey "$2" -pkeyopt "context-string:$1" -in "$3" -out "$4"
}

sha384() { sha384sum "$1" | cut -d' ' -f1; }

# The longest life the app accepts (crypto/release.rs).
MAX_DAYS=400

work=''
partial=''
trap '[ -z "$work" ] || rm -r "$work"; [ -z "$partial" ] || rm -f "$partial"' EXIT

case "${1:-}" in
  keygen)
    [ -n "${2:-}" ] || die "keygen <private.pem>"
    [ ! -e "$2" ] && [ ! -L "$2" ] || die "$2 exists; not overwriting a key"
    umask 077
    # The unencrypted key stays in this shell's memory: it is never a file.
    secret=$(openssl genpkey -algorithm SLH-DSA-SHA2-256s)
    partial="$2.partial.$$"
    if [ "${PQ_SIGN_NO_PASSPHRASE:-}" = 1 ]; then
      printf '%s\n' "$secret" > "$partial"
    else
      # scrypt: 16 MiB per guess, eight times over. openssl refuses to open
      # keys that need more than 32 MiB.
      printf '%s\n' "$secret" | openssl pkcs8 -topk8 -v2 aes-256-cbc \
        -scrypt -scrypt_N 16384 -scrypt_r 8 -scrypt_p 8 -out "$partial" \
        || die "no key written"
    fi
    [ -s "$partial" ] || die "no key written"
    mv -n "$partial" "$2"
    [ ! -e "$partial" ] || die "$2 appeared meanwhile; not overwriting a key"
    printf '%s%s\n' "$PREFIX" "$(printf '%s\n' "$secret" | openssl pkey -pubout -outform DER | tail -c 64 | base64 -w0)"
    ;;
  pubkey) pubkey "$2" ;;
  registry)
    [ $# -eq 3 ] || die "registry <private.pem> <index.json>"
    jq -e '(.sequence | type == "number") and (.expires > now)' "$3" > /dev/null \
      || die "the index needs a numeric sequence and a future expires (Unix seconds)"
    sign "$REGISTRY_CONTEXT" "$2" "$3" "$3.slhdsa"
    ;;
  release)
    [ $# -ge 4 ] || die "release <private.pem> <latest.json> <dir> [days]"
    key="$2" manifest="$3" dir="$4" days="${5:-180}"
    [ "$days" -le "$MAX_DAYS" ] || die "the app refuses release information valid longer than $MAX_DAYS days"
    work=$(mktemp -d)
    platforms='{}'
    while IFS=$'\t' read -r platform url; do
      file="${url##*/}"
      [ -f "$dir/$file" ] || die "$file ($platform) is not in $dir"
      platforms=$(jq -c --arg p "$platform" --arg f "$file" --arg h "$(sha384 "$dir/$file")" \
        --argjson s "$(stat -c %s "$dir/$file")" '.[$p] = {file: $f, sha384: $h, size: $s}' <<<"$platforms")
    done < <(jq -r '.platforms | to_entries[] | [.key, .value.url] | @tsv' "$manifest")
    [ "$platforms" != '{}' ] || die "no platforms in $manifest"
    now=$(date +%s)
    jq -cj --argjson p "$platforms" --argjson now "$now" --argjson days "$days" \
      '{format: 1, product: "oxitune", version: .version, issued: $now, expires: ($now + $days * 86400), platforms: $p}' \
      "$manifest" > "$work/release"
    sign "$UPDATE_CONTEXT" "$key" "$work/release" "$work/signature"
    base64 -w0 "$work/signature" > "$work/signature.b64"
    jq --rawfile r "$work/release" --rawfile s "$work/signature.b64" \
      '.release = $r | .release_signature = $s' "$manifest" > "$work/manifest"
    cp "$work/manifest" "$manifest"
    ;;
  refresh)
    [ $# -ge 6 ] || die "refresh <private.pem> <latest.json> <dir> <software.rs> <tauri.conf.json> [days]"
    # Never re-sign something that wasn't signed before: check first.
    bash "$0" verify "$3" "$4" "$5" "$6" -100000 || die "not refreshing: the current signatures don't verify"
    bash "$0" release "$2" "$3" "$4" "${7:-180}"
    # The new signature must be by a key the app trusts.
    bash "$0" verify "$3" "$4" "$5" "$6" 0
    ;;
  verify)
    [ $# -ge 5 ] || die "verify <latest.json> <dir> <software.rs> <tauri.conf.json> [min days left]"
    manifest="$2" dir="$3" source="$4" conf="$5" min_days="${6:-0}"
    command -v minisign > /dev/null || die "minisign is not installed"
    work=$(mktemp -d)
    jq -ej '.release | strings' "$manifest" > "$work/release" || die "no signed release in $manifest"
    jq -ej '.release_signature | strings' "$manifest" | base64 -d > "$work/signature" || die "no post-quantum signature"
    verified=''
    for key in $(source_keys "$source" UPDATE_PQ_KEYS); do
      # SubjectPublicKeyInfo for id-slh-dsa-sha2-256s, then the raw key.
      { printf '\x30\x50\x30\x0b\x06\x09\x60\x86\x48\x01\x65\x03\x04\x03\x18\x03\x41\x00'
        base64 -d <<<"${key#"$PREFIX"}"; } > "$work/public.der"
      if openssl pkeyutl -verify -rawin -pubin -keyform DER -inkey "$work/public.der" \
        -pkeyopt "context-string:$UPDATE_CONTEXT" -in "$work/release" -sigfile "$work/signature" > /dev/null 2>&1; then
        verified=1
      fi
    done
    [ -n "$verified" ] || die "the post-quantum signature matches none of the keys in $source"
    jq -e --slurpfile m "$manifest" --argjson min "$min_days" '
      .format == 1 and .product == "oxitune" and .version == $m[0].version
      and (.platforms | keys) == ($m[0].platforms | keys)
      and .expires > now + $min * 86400' "$work/release" > /dev/null \
      || die "the signed release doesn't match the manifest, or expires within $min_days days"
    jq -er '.plugins.updater.pubkey' "$conf" | base64 -d > "$work/minisign.pub"
    while IFS=$'\t' read -r platform url; do
      file="${url##*/}"
      read -r signed_file hash size < <(jq -r --arg p "$platform" '.platforms[$p] | "\(.file) \(.sha384) \(.size)"' "$work/release")
      [ "$file" = "$signed_file" ] || die "$platform: $file is not the signed file name"
      [ "$(stat -c %s "$dir/$file")" = "$size" ] && [ "$(sha384 "$dir/$file")" = "$hash" ] \
        || die "$platform: $file differs from the signed file"
      jq -r --arg p "$platform" '.platforms[$p].signature' "$manifest" | base64 -d > "$work/file.minisig"
      minisign -Vq -p "$work/minisign.pub" -x "$work/file.minisig" -m "$dir/$file" \
        || die "$platform: bad minisign signature"
    done < <(jq -r '.platforms | to_entries[] | [.key, .value.url] | @tsv' "$manifest")
    echo "pq-sign: both signatures verify"
    ;;
  gate)
    [ $# -eq 2 ] || die "gate <software.rs>"
    update=$(source_keys "$2" UPDATE_PQ_KEYS) official=$(source_keys "$2" OFFICIAL_PQ_KEYS)
    [ -n "$update" ] || die "UPDATE_PQ_KEYS is empty: no release without the production update key"
    [ -n "$official" ] || die "OFFICIAL_PQ_KEYS is empty: no release without the production registry key"
    for key in $update $official; do
      [ "$(base64 -d <<<"${key#"$PREFIX"}" | wc -c)" = 64 ] || die "malformed key: $key"
    done
    for key in $update; do
      ! grep -qxF "$key" <<<"$official" || die "the update and registry keys must be different"
    done
    ;;
  *) die "keygen | pubkey | release | refresh | registry | verify | gate (see the header)" ;;
esac
