#!/usr/bin/env bash
# SLH-DSA-SHA2-256s (FIPS 205) signing for plugin registries and app updates.
# Needs OpenSSL 3.5 or newer. Keep the private key offline.
#
#   pq-sign.sh keygen <private.pem>            new key; prints the public key line
#   pq-sign.sh pubkey <private.pem>
#   pq-sign.sh sign registry <private.pem> <index.json>   writes <index.json>.slhdsa
#   pq-sign.sh sign update   <private.pem> <installer>    writes <installer>.slhdsa
#   pq-sign.sh manifest <latest.json> <dir with the installers and .slhdsa files>
#                                              adds "slhdsa_signature" per platform
set -euo pipefail

die() { echo "pq-sign: $*" >&2; exit 1; }

pubkey() {
  # The raw 64-byte public key is the tail of the DER encoding.
  printf 'slh-dsa-sha2-256s:%s\n' "$(openssl pkey -in "$1" -pubout -outform DER | tail -c 64 | base64 -w0)"
}

case "${1:-}" in
  keygen)
    [ -n "${2:-}" ] || die "keygen <private.pem>"
    [ ! -e "$2" ] || die "$2 exists; not overwriting a key"
    (umask 077 && openssl genpkey -algorithm SLH-DSA-SHA2-256s -out "$2")
    pubkey "$2"
    ;;
  pubkey) pubkey "$2" ;;
  sign)
    case "${2:-}" in
      registry) context=oxitune-registry-v1 ;;
      update) context=oxitune-update-v1 ;;
      *) die "sign registry|update <private.pem> <file>" ;;
    esac
    openssl pkeyutl -sign -rawin -inkey "$3" -pkeyopt "context-string:$context" -in "$4" -out "$4.slhdsa"
    ;;
  manifest)
    manifest="$2" dir="$3"
    for platform in $(jq -r '.platforms | keys[]' "$manifest"); do
      name=$(jq -r --arg p "$platform" '.platforms[$p].url | split("/") | last' "$manifest")
      [ -f "$dir/$name.slhdsa" ] || die "no signature for $name ($platform)"
      jq --arg p "$platform" --arg s "$(base64 -w0 "$dir/$name.slhdsa")" \
        '.platforms[$p].slhdsa_signature = $s' "$manifest" > "$manifest.tmp"
      mv "$manifest.tmp" "$manifest"
    done
    ;;
  *) die "keygen | pubkey | sign | manifest (see the header)" ;;
esac
