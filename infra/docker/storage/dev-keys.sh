#!/usr/bin/env bash
# Turns on file storage for the DEV stack (infra/docker/docker-compose.yml), once per checkout (T-0111 F0):
# writes a random key pair and COMPOSE_PROFILES=files into the gitignored infra/docker/.env. After that the usual
# `up -d --wait` starts the storage beside the database and the usual `down -v` wipes both. Never prints a key.
# The demo does not need this: scripts/demo-up.sh generates its own keys.
#
#   bash infra/docker/storage/dev-keys.sh
set -euo pipefail

dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
env_file="$dir/.env"
git -C "$dir" check-ignore -q "$env_file" || { echo "refusing: $env_file is not gitignored" >&2; exit 1; }

gen() { LC_ALL=C tr -dc 'A-Za-z0-9' </dev/urandom | head -c "$1"; }
umask 077
touch "$env_file"
set_if_missing() {
  grep -Eq "^$1=.+" "$env_file" && return 0
  # The whole new file beside the old one, then a rename: a failed write (disk full) leaves the old file whole.
  if ! { awk -v empty="$1=" '$0 != empty' "$env_file" && printf '%s=%s\n' "$1" "$2"; } >"$env_file.tmp"; then
    rm -f "$env_file.tmp"
    echo "$env_file could not be written (disk full?); it is unchanged" >&2
    exit 1
  fi
  mv "$env_file.tmp" "$env_file"
  echo "set $1"
}
set_if_missing LOCAL_S3_ACCESS_KEY "$(gen 20)"
set_if_missing LOCAL_S3_SECRET_KEY "$(gen 40)"
set_if_missing COMPOSE_PROFILES files
grep -Eq '^COMPOSE_PROFILES=(.*,)?files(,.*)?$' "$env_file" \
  || { echo "COMPOSE_PROFILES in $env_file does not contain 'files': add it" >&2; exit 1; }
echo "file storage is on for the dev stack (keys in infra/docker/.env, gitignored)"
