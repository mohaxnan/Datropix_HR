#!/usr/bin/env bash
# Checks a RUNNING local file storage (T-0111 F0): upload, download, same bytes; everything without the right key is
# refused. Requests are signed by curl itself (--aws-sigv4); keys go to curl on stdin, never on a command line.
#
#   bash infra/docker/storage/check.sh demo           # the demo's storage  (infra/docker/demo/.env)
#   bash infra/docker/storage/check.sh dev            # the dev stack's     (infra/docker/.env)
#   bash infra/docker/storage/check.sh demo keep      # same, and leaves one object behind for `verify`
#   bash infra/docker/storage/check.sh demo verify    # that object is still there (after a restart), then removes it
# STORAGE_CHECK_ENV_FILE=<file> reads another env file (CI, tests).
set -euo pipefail

dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
case "${1:-demo}" in
  demo) env_file="$dir/demo/.env"; prefix=DEMO; default_port=58333 ;;
  dev) env_file="$dir/.env"; prefix=LOCAL; default_port=58334 ;;
  *) echo "usage: check.sh [demo|dev] [keep|verify]" >&2; exit 2 ;;
esac
action="${2:-check}"
case "$action" in check | keep | verify) ;; *) echo "usage: check.sh [demo|dev] [keep|verify]" >&2; exit 2 ;; esac
env_file="${STORAGE_CHECK_ENV_FILE:-$env_file}"
[ -f "$env_file" ] || { echo "storage check: $env_file not found (is the stack set up?)" >&2; exit 1; }
value() { sed -n "s/^$1=//p" "$env_file" | tail -n 1 | tr -d '\r'; }
access="$(value "${prefix}_S3_ACCESS_KEY")"
secret="$(value "${prefix}_S3_SECRET_KEY")"
port="$(value "${prefix}_S3_PORT")"
port_var="${prefix}_S3_PORT"
port="${!port_var:-${port:-$default_port}}"
[ -n "$access" ] && [ -n "$secret" ] || { echo "storage check: no ${prefix}_S3_* keys in $env_file" >&2; exit 1; }
bucket=datropix-files
base="http://127.0.0.1:$port/$bucket"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
fails=0
expect() { # $1 what, $2 expected HTTP status, $3 actual
  if [ "$2" = "$3" ]; then echo "ok   $1 ($3)"; else echo "FAIL $1: expected HTTP $2, got $3"; fails=$((fails + 1)); fi
}
request() { # $1 access key, $2 secret key, rest: curl arguments. Prints the HTTP status (000 = no answer).
  local user="$1:$2"
  shift 2
  printf 'user = "%s"\naws-sigv4 = "aws:amz:us-east-1:s3"\n' "$user" \
    | curl -sS -m 20 -o "$tmp/out" -w '%{http_code}' -K - "$@" || true
}
signed() { request "$access" "$secret" "$@"; }
anonymous() { curl -sS -m 20 -o "$tmp/anon" -w '%{http_code}' "$@" || true; }
same_bytes() { # $1 what, $2 file
  if cmp -s "$2" "$tmp/out"; then echo "ok   $1"; else echo "FAIL $1"; fails=$((fails + 1)); fi
}

kept="$base/local-check/kept.txt"
printf 'invented content that must survive a restart\n' >"$tmp/kept"
if [ "$action" = verify ]; then
  expect "the kept object is still there" 200 "$(signed "$kept")"
  same_bytes "the kept object has the same bytes" "$tmp/kept"
  expect "remove the kept object" 204 "$(signed -X DELETE "$kept")"
else
  object="$base/local-check/$$-$RANDOM.bin"
  head -c 300000 /dev/urandom >"$tmp/in" # invented content
  expect "upload with the key" 200 "$(signed -T "$tmp/in" "$object")"
  expect "download with the key" 200 "$(signed "$object")"
  same_bytes "downloaded bytes equal the uploaded bytes" "$tmp/in"
  # The object exists at this point, so a refusal below is about access, not about a missing file.
  expect "download without a key is refused" 403 "$(anonymous "$object")"
  expect "bucket listing without a key is refused" 403 "$(anonymous "$base/?list-type=2")"
  expect "upload without a key is refused" 403 "$(anonymous -T "$tmp/in" "$base/local-check/anonymous.bin")"
  expect "download with a wrong secret is refused" 403 "$(request "$access" "wrong-$RANDOM" "$object")"
  expect "remove the object" 204 "$(signed -X DELETE "$object")"
  expect "the removed object is gone" 404 "$(signed "$object")"
  if [ "$action" = keep ]; then expect "keep one object" 200 "$(signed -T "$tmp/kept" "$kept")"; fi
fi

[ "$fails" = 0 ] || { echo "storage check: $fails failed" >&2; exit 1; }
echo "storage check: all passed"
