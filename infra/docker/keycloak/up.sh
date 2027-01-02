#!/usr/bin/env bash
# Local Keycloak dev stack (T-0102 spike, promoted by T-0103): generate the local passwords (once) into the gitignored .env, then start + wait.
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
    # The whole new file beside the old one, then a rename: a failed write (disk full) leaves the old file whole.
    if ! { awk -v empty="$name=" '$0 != empty' "$env_file" && printf '%s=%s\n' "$name" "$value"; } >"$env_file.tmp"; then
      rm -f "$env_file.tmp"
      echo "$env_file could not be written (disk full?); it is unchanged" >&2
      exit 1
    fi
    mv "$env_file.tmp" "$env_file"
    echo "generated $name"
  fi
}
set_if_missing KC_BOOTSTRAP_ADMIN_USERNAME local-admin
set_if_missing KC_BOOTSTRAP_ADMIN_PASSWORD "$(gen)"
set_if_missing KC_DEMO_ADMIN_PASSWORD "$(gen)"
set_if_missing KC_DEMO_EMPLOYEE_PASSWORD "$(gen)"
set_if_missing KC_DB_PASSWORD "$(gen)"
set_if_missing KC_DEV_TEST_CLIENT_SECRET "$(gen)"

docker compose -f "$dir/docker-compose.yml" up -d --wait

port="${KC_DEV_PORT:-58080}"
mail_port="${KC_DEV_MAIL_PORT:-58025}"
cat <<EOF

Keycloak (local dev stack) is up.
  Tenant login page : http://localhost:$port/realms/datropix-demo/account
  Admin console     : http://localhost:$port/admin   (this machine only)
  Mail catcher      : http://localhost:$mail_port    (verify-email / action mails; nothing is delivered)
  Users             : tenant.admin (TOTP set-up at first login), employee.demo
  Passwords         : infra/docker/keycloak/.env   (generated, gitignored, local only)
  Stop / wipe       : docker compose -f infra/docker/keycloak/docker-compose.yml down [-v]
EOF
