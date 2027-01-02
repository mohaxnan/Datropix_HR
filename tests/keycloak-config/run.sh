#!/usr/bin/env bash
# KC-7 / KC-8 Keycloak config tests (T-0104, ADR-0017 D8). Starts the test-only stack (own compose project, own
# loopback ports), waits until healthy, then runs the offline (static) and live suites.
# Generates throwaway passwords once into the gitignored tests/keycloak-config/.env. Never prints a password.
#
#   bash tests/keycloak-config/run.sh            # start (if needed) + static + live tests
#   bash tests/keycloak-config/run.sh --static   # offline checks only (no Docker)
#   KCT_KEEP=1 bash tests/keycloak-config/run.sh # keep the stack running afterwards (default: down -v)
#   KCT_PROJECT=x KCT_KC_PORT=… KCT_MAILPIT_PORT=… KCT_RECEIVER_PORT=… bash …/run.sh   # own project + ports
#   (the same names can also go into the gitignored .env; compose.yml and lib.mjs read them with the same defaults)
set -euo pipefail

dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
env_file="$dir/.env"
compose=(docker compose -f "$dir/compose.yml" --env-file "$env_file")

node --test "$dir/static.test.mjs"
if [ "${1:-}" = "--static" ]; then exit 0; fi

gen() { LC_ALL=C tr -dc 'A-Za-z0-9' </dev/urandom | head -c 24; }

# Fail closed if .env would be tracked by git.
if git -C "$dir" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  if ! git -C "$dir" check-ignore -q "$env_file"; then
    echo "refusing: $env_file is not gitignored" >&2
    exit 1
  fi
fi
umask 077
touch "$env_file"
set_if_missing() {
  local name="$1" value="$2"
  if ! grep -Eq "^${name}=.+" "$env_file"; then
    # The whole new file beside the old one, then a rename: a failed write (disk full) leaves the old file whole.
    if ! { awk -v empty="$name=" '$0 != empty' "$env_file" && printf '%s=%s\n' "$name" "$value"; } >"$env_file.tmp"; then
      rm -f "$env_file.tmp"
      echo "$env_file could not be written (disk full?); it is unchanged" >&2
      exit 1
    fi
    mv "$env_file.tmp" "$env_file"
  fi
}
set_if_missing KCT_ADMIN_PASSWORD "$(gen)"
set_if_missing KCT_DB_PASSWORD "$(gen)"

cleanup() {
  if [ "${KCT_KEEP:-0}" != "1" ]; then "${compose[@]}" down -v >/dev/null 2>&1 || true; fi
}
trap cleanup EXIT

"${compose[@]}" up -d --wait
node --test --test-concurrency=1 "$dir/live.test.mjs"
