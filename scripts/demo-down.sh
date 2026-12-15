#!/usr/bin/env bash
# Stops the local demo (T-0115) and REMOVES its volumes: the next scripts/demo-up.sh starts from clean synthetic data.
#
#   bash scripts/demo-down.sh            # stop api + worker + web, docker compose down -v (keeps infra/docker/demo/.env)
#   bash scripts/demo-down.sh --purge    # same, and delete infra/docker/demo/.env (new passwords next time)
#
# Touches only the demo's own compose project (DEMO_PROJECT, default datropix-demo) and the processes it started.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
demo="$root/infra/docker/demo"
env_file="$demo/.env"
state="$demo/.state"

# shellcheck source=scripts/demo-proc.sh
. "$root/scripts/demo-proc.sh"
stop_proc "$state/web.pid"
stop_proc "$state/api.pid"
stop_proc "$state/worker.pid"
echo "stopped api + worker + web"

# `down` needs every variable the file references but never uses the values, so placeholders always do: no .env yet, or
# a .env from before a newer password existed (T-0111: the storage keys). Project name + ports still come from .env.
env_args=()
if [ -s "$env_file" ]; then env_args=(--env-file "$env_file"); fi
DEMO_POSTGRES_PASSWORD=x DEMO_APP_ROLE_PASSWORD=x DEMO_KC_DB_PASSWORD=x DEMO_KC_ADMIN_PASSWORD=x \
  DEMO_S3_ACCESS_KEY=x DEMO_S3_SECRET_KEY=x \
  docker compose ${env_args[@]+"${env_args[@]}"} -f "$demo/compose.yml" down -v --remove-orphans
rm -rf "$state"

if [ "${1:-}" = "--purge" ]; then
  rm -f "$env_file"
  echo "deleted infra/docker/demo/.env"
fi
echo "demo stopped, volumes removed"
