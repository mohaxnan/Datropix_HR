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

stop_pid() { # pid file → stop that process tree (Windows: taskkill /T; else kill)
  local file="$1" pid winpid now
  [ -f "$file" ] || return 0
  read -r pid winpid <"$file" || true
  # Git Bash: `nohup x.exe &` gets its real Windows pid only after the exec, so ask again now.
  now="$(cat "/proc/${pid:-0}/winpid" 2>/dev/null || true)"
  if command -v taskkill >/dev/null 2>&1; then
    for id in $now $winpid; do taskkill //PID "$id" //T //F >/dev/null 2>&1 || true; done
  fi
  [ -z "${pid:-}" ] || kill "$pid" 2>/dev/null || true
  rm -f "$file"
}
stop_pid "$state/web.pid"
stop_pid "$state/api.pid"
stop_pid "$state/worker.pid"
echo "stopped api + worker + web"

# `down` needs the variables the file references; without a .env (never started) use throwaway placeholders.
if [ -s "$env_file" ]; then
  docker compose --env-file "$env_file" -f "$demo/compose.yml" down -v --remove-orphans
else
  DEMO_POSTGRES_PASSWORD=x DEMO_APP_ROLE_PASSWORD=x DEMO_KC_DB_PASSWORD=x DEMO_KC_ADMIN_PASSWORD=x \
    docker compose -f "$demo/compose.yml" down -v --remove-orphans
fi
rm -rf "$state"

if [ "${1:-}" = "--purge" ]; then
  rm -f "$env_file"
  echo "deleted infra/docker/demo/.env"
fi
echo "demo stopped, volumes removed"
