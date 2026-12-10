#!/usr/bin/env bash
# Local Keycloak spike (T-0102): generate the local passwords (once) into the gitignored .env, then start + wait.
# LOCAL ONLY. Never prints a password. Re-running keeps existing values and only fills missing/empty ones.
#
#   bash infra/docker/keycloak/up.sh          # Git Bash on Windows, any bash on macOS/Linux
set -euo pipefail

dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
env_file="$dir/.env"

# 24 chars from [A-Za-z0-9] (~142 bits); >= 12 (realm policy) and <= 64 (maxLength). LC_ALL=C: bytes, not locale chars.
gen() { LC_ALL=C tr -dc 'A-Za-z0-9' </dev/urandom | head -c 24; }

# Fail closed if .env would be tracked by git (root .gitignore rule `.env` must cover it).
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
    # Drop an empty "NAME=" line first, then append the value.
    grep -Ev "^${name}=$" "$env_file" >"$env_file.tmp" || true
    mv "$env_file.tmp" "$env_file"
    printf '%s=%s\n' "$name" "$value" >>"$env_file"
    echo "generated $name"
  fi
}
set_if_missing KC_BOOTSTRAP_ADMIN_USERNAME local-admin
set_if_missing KC_BOOTSTRAP_ADMIN_PASSWORD "$(gen)"
set_if_missing KC_DEMO_ADMIN_PASSWORD "$(gen)"
set_if_missing KC_DEMO_EMPLOYEE_PASSWORD "$(gen)"
set_if_missing KC_DB_PASSWORD "$(gen)"

docker compose -f "$dir/docker-compose.yml" up -d --wait

cat <<'EOF'

Keycloak (local spike) is up.
  Tenant login page : http://localhost:58080/realms/datropix-demo/account
  Admin console     : http://localhost:58080/admin   (this machine only)
  Users             : tenant.admin (TOTP set-up at first login), employee.demo
  Passwords         : infra/docker/keycloak/.env   (generated, gitignored, local only)
  Stop / wipe       : docker compose -f infra/docker/keycloak/docker-compose.yml down [-v]
EOF
