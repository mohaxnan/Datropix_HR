#!/usr/bin/env bash
# ONE-COMMAND LOCAL DEMO (T-0115). LOCAL ONLY, SYNTHETIC DATA ONLY. Never prints a password.
#
#   bash scripts/demo-up.sh            # Git Bash on Windows (or scripts/demo-up.ps1), any bash on macOS/Linux
#   bash scripts/demo-down.sh          # stop everything + remove the volumes (clean data next time)
#
# What it does (re-running is safe; every step is idempotent):
#   1. generates the local passwords once into infra/docker/demo/.env (gitignored; refuses if it is not ignored)
#   2. builds the api + migrate binaries (cargo; CARGO_TARGET_DIR is honoured)
#   3. starts the demo stack (infra/docker/demo/compose.yml): app Postgres, Keycloak 26.8.2 with the T-0104 realm
#      baseline + the datropix login theme (T-0095, only if web/keycloak-theme/datropix exists), mail catcher
#   4. applies the migrations (backend/migrations, as app_migrator)
#   5. creates the synthetic Keycloak users tenant.admin + employee.demo and reads the client secrets into .env
#   6. seeds the synthetic company (infra/docker/demo/seed.sql): 1 company, 2 legal entities, OWNER + EMPLOYEE
#   7. starts the api and the web dev server in the background (logs + pids in infra/docker/demo/.state/)
#
# Knobs (environment or infra/docker/demo/.env): DEMO_DB_PORT (55440), DEMO_KC_PORT (58280), DEMO_MAIL_PORT (58225),
# DEMO_API_PORT (58300), DEMO_WEB_PORT (5180), DEMO_PROJECT (datropix-demo). Memory budget: README in infra/docker/demo.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
demo="$root/infra/docker/demo"
env_file="$demo/.env"
state="$demo/.state"

say() { printf '==> %s\n' "$*"; }
die() { printf 'demo-up: %s\n' "$*" >&2; exit 1; }

for tool in docker node npm cargo curl; do
  command -v "$tool" >/dev/null 2>&1 || die "missing tool: $tool (see infra/docker/demo/README.md)"
done
docker info >/dev/null 2>&1 || die "Docker is not running"

# --- 1. local passwords (once) -------------------------------------------------------------------------------------
if git -C "$root" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  git -C "$root" check-ignore -q "$env_file" || die "refusing: $env_file is not gitignored"
  git -C "$root" check-ignore -q "$state/x" || die "refusing: $state is not gitignored"
fi
umask 077
mkdir -p "$state"
touch "$env_file"
# 24 chars [A-Za-z0-9] (~142 bits): within the realm policy (12..64), no shell/URL special characters.
gen() { LC_ALL=C tr -dc 'A-Za-z0-9' </dev/urandom | head -c 24; }
set_if_missing() {
  if ! grep -Eq "^$1=.+" "$env_file"; then
    grep -Ev "^$1=$" "$env_file" >"$env_file.tmp" || true
    mv "$env_file.tmp" "$env_file"
    printf '%s=%s\n' "$1" "$2" >>"$env_file"
    echo "generated $1"
  fi
}
for name in DEMO_POSTGRES_PASSWORD DEMO_APP_ROLE_PASSWORD DEMO_KC_DB_PASSWORD DEMO_KC_ADMIN_PASSWORD \
            DEMO_TENANT_ADMIN_PASSWORD DEMO_EMPLOYEE_PASSWORD; do
  set_if_missing "$name" "$(gen)"
done
set -a
# shellcheck disable=SC1090
. "$env_file"
set +a
DEMO_DB_PORT="${DEMO_DB_PORT:-55440}"
DEMO_KC_PORT="${DEMO_KC_PORT:-58280}"
DEMO_MAIL_PORT="${DEMO_MAIL_PORT:-58225}"
DEMO_API_PORT="${DEMO_API_PORT:-58300}"
DEMO_WEB_PORT="${DEMO_WEB_PORT:-5180}"
export DEMO_DB_PORT DEMO_KC_PORT DEMO_MAIL_PORT DEMO_API_PORT DEMO_WEB_PORT

compose=(docker compose --env-file "$env_file" -f "$demo/compose.yml")
if [ -f "$root/web/keycloak-theme/datropix/login/theme.properties" ]; then
  compose+=(-f "$demo/compose.theme.yml")
  theme="datropix theme (T-0095)"
else
  theme="Keycloak default theme (web/keycloak-theme/datropix not found)"
fi

# --- 2. binaries -----------------------------------------------------------------------------------------------------
say "building api + migrate (first run: several minutes)"
cargo build --quiet --manifest-path "$root/backend/Cargo.toml" -p api --bin api --bin demo-seed-people --bin demo-seed-leave --bin demo-seed-time --bin demo-seed-payroll --bin demo-seed-eos-loans --bin demo-seed-custody-discipline -p db --bin migrate
target="${CARGO_TARGET_DIR:-$root/backend/target}"
exe=""
case "$(uname -s)" in MINGW* | MSYS* | CYGWIN*) exe=".exe" ;; esac
api_bin="$target/debug/api$exe"
migrate_bin="$target/debug/migrate$exe"
people_seed_bin="$target/debug/demo-seed-people$exe"
leave_seed_bin="$target/debug/demo-seed-leave$exe"
time_seed_bin="$target/debug/demo-seed-time$exe"
payroll_seed_bin="$target/debug/demo-seed-payroll$exe"
eos_loans_seed_bin="$target/debug/demo-seed-eos-loans$exe"
custody_seed_bin="$target/debug/demo-seed-custody-discipline$exe"
[ -x "$api_bin" ] && [ -x "$migrate_bin" ] && [ -x "$people_seed_bin" ] && [ -x "$leave_seed_bin" ] &&
  [ -x "$time_seed_bin" ] && [ -x "$payroll_seed_bin" ] && [ -x "$eos_loans_seed_bin" ] && [ -x "$custody_seed_bin" ] ||
  die "built binaries not found under $target/debug"

# Local dev key-encryption key (T-0117: identity numbers are field-encrypted, ADR-0013). Generated once into
# the gitignored state folder; local only (the api refuses SECRETS_KEK=local outside local/test).
kek_file="$state/dev-kek.key"
[ -s "$kek_file" ] || head -c 32 /dev/urandom | base64 >"$kek_file"

# --- 3. containers ---------------------------------------------------------------------------------------------------
say "starting containers (Keycloak's first boot can take a few minutes)"
"${compose[@]}" up -d --wait --wait-timeout 1500

# --- 4. migrations ---------------------------------------------------------------------------------------------------
say "applying migrations"
DATABASE_MIGRATOR_URL="postgres://app_migrator:$DEMO_APP_ROLE_PASSWORD@127.0.0.1:$DEMO_DB_PORT/datropix" \
  APP_ENV=local "$migrate_bin" >"$state/migrate.log" 2>&1 || { tail -20 "$state/migrate.log" >&2; die "migrations failed"; }

# --- 5. Keycloak users + client secrets ------------------------------------------------------------------------------
say "Keycloak: demo users + client secrets"
kc_base="http://localhost:$DEMO_KC_PORT"
subs="$(node "$demo/keycloak-setup.mjs" "$env_file" "$kc_base" "http://localhost:$DEMO_WEB_PORT")"
admin_sub="$(printf '%s\n' "$subs" | sed -n 's/^admin_sub=//p')"
employee_sub="$(printf '%s\n' "$subs" | sed -n 's/^employee_sub=//p')"
[ -n "$admin_sub" ] && [ -n "$employee_sub" ] || die "Keycloak set-up returned no user ids"
set -a
# shellcheck disable=SC1090
. "$env_file"
set +a
issuer="$kc_base/realms/datropix"

# --- 6. synthetic data -----------------------------------------------------------------------------------------------
say "seeding the synthetic company"
# MSYS_NO_PATHCONV: Git Bash would otherwise rewrite the container path /demo/seed.sql into a Windows path.
MSYS_NO_PATHCONV=1 "${compose[@]}" exec -T db psql -q -U postgres -d datropix -v issuer="$issuer" -v admin_sub="$admin_sub" \
  -v employee_sub="$employee_sub" -f /demo/seed.sql
say "seeding 40 synthetic employees (T-0117)"
APP_ENV=local DEMO_TENANT_ID=d3000000-0000-4000-a000-000000000001 SECRETS_LOCAL_KEK_FILE="$kek_file" \
  DATABASE_URL="postgres://app_user:$DEMO_APP_ROLE_PASSWORD@127.0.0.1:$DEMO_DB_PORT/datropix" \
  "$people_seed_bin" || die "people seed failed"
say "seeding leave: balances, past and pending requests (T-0118)"
APP_ENV=local DEMO_TENANT_ID=d3000000-0000-4000-a000-000000000001 \
  DEMO_ADMIN_USER_ID=d3000000-0000-4000-b000-000000000001 DEMO_EMPLOYEE_USER_ID=d3000000-0000-4000-b000-000000000002 \
  DATABASE_URL="postgres://app_user:$DEMO_APP_ROLE_PASSWORD@127.0.0.1:$DEMO_DB_PORT/datropix" \
  "$leave_seed_bin" || die "leave seed failed"
say "seeding attendance: shifts, one month of punches, a pending correction (T-0120)"
APP_ENV=local DEMO_TENANT_ID=d3000000-0000-4000-a000-000000000001 \
  DEMO_EMPLOYEE_USER_ID=d3000000-0000-4000-b000-000000000002 \
  DATABASE_URL="postgres://app_user:$DEMO_APP_ROLE_PASSWORD@127.0.0.1:$DEMO_DB_PORT/datropix" \
  "$time_seed_bin" || die "attendance seed failed"
say "seeding payroll: pay components, one calculated run of last month (T-0121)"
APP_ENV=local DEMO_TENANT_ID=d3000000-0000-4000-a000-000000000001 \
  DATABASE_URL="postgres://app_user:$DEMO_APP_ROLE_PASSWORD@127.0.0.1:$DEMO_DB_PORT/datropix" \
  "$payroll_seed_bin" || die "payroll seed failed"
say "seeding loans + end of service: 3 loans, one settlement draft (T-0122)"
APP_ENV=local DEMO_TENANT_ID=d3000000-0000-4000-a000-000000000001 \
  DATABASE_URL="postgres://app_user:$DEMO_APP_ROLE_PASSWORD@127.0.0.1:$DEMO_DB_PORT/datropix" \
  "$eos_loans_seed_bin" || die "loans/eos seed failed"
say "seeding custody + discipline: 6 assets (4 assigned), 3 approved violations (T-0124)"
APP_ENV=local DEMO_TENANT_ID=d3000000-0000-4000-a000-000000000001 \
  DATABASE_URL="postgres://app_user:$DEMO_APP_ROLE_PASSWORD@127.0.0.1:$DEMO_DB_PORT/datropix" \
  "$custody_seed_bin" || die "custody/discipline seed failed"

# --- 7. api + web (background) ---------------------------------------------------------------------------------------
stop_pid() { # pid file → stop that process tree (Windows: taskkill /T; else kill)
  local file="$1" pid winpid
  [ -f "$file" ] || return 0
  read -r pid winpid <"$file" || true
  if [ -n "${winpid:-}" ] && command -v taskkill >/dev/null 2>&1; then
    taskkill //PID "$winpid" //T //F >/dev/null 2>&1 || true
  elif [ -n "${pid:-}" ]; then
    kill "$pid" 2>/dev/null || true
  fi
  rm -f "$file"
}
remember_pid() { # $1 pid file, $2 pid
  local winpid=""
  [ -r "/proc/$2/winpid" ] && winpid="$(cat "/proc/$2/winpid")"
  printf '%s %s\n' "$2" "$winpid" >"$1"
}
wait_http() { # $1 url, $2 what, $3 log
  for _ in $(seq 1 180); do
    curl -fsS -o /dev/null "$1" 2>/dev/null && return 0
    sleep 1
  done
  tail -20 "$3" >&2
  die "$2 did not answer at $1"
}

say "starting the api on 127.0.0.1:$DEMO_API_PORT"
stop_pid "$state/api.pid"
APP_ENV=local LOG_LEVEL=info API_BIND_ADDR="127.0.0.1:$DEMO_API_PORT" \
  DATABASE_URL="postgres://app_user:$DEMO_APP_ROLE_PASSWORD@127.0.0.1:$DEMO_DB_PORT/datropix" \
  OIDC_ISSUER="$issuer" OIDC_CLIENT_ID=datropix-api OIDC_CLIENT_SECRET="$DEMO_OIDC_CLIENT_SECRET" \
  OIDC_REDIRECT_URI="http://localhost:$DEMO_WEB_PORT/auth/callback" \
  KEYCLOAK_PROVISIONING_CLIENT_ID=datropix-provisioning \
  KEYCLOAK_PROVISIONING_CLIENT_SECRET="$DEMO_PROVISIONING_CLIENT_SECRET" \
  WEB_ORIGIN="http://localhost:$DEMO_WEB_PORT" \
  SECRETS_KEK=local SECRETS_LOCAL_KEK_FILE="$kek_file" \
  nohup "$api_bin" >"$state/api.log" 2>&1 &
remember_pid "$state/api.pid" $!
wait_http "http://127.0.0.1:$DEMO_API_PORT/health" "the api" "$state/api.log"

if [ ! -d "$root/node_modules/vite" ] && [ ! -d "$root/web/node_modules/vite" ]; then
  say "installing web dependencies (npm ci, once)"
  npm ci --prefix "$root" --no-audit --no-fund >"$state/npm-ci.log" 2>&1 || { tail -20 "$state/npm-ci.log" >&2; die "npm ci failed"; }
fi
say "starting the web dev server on http://localhost:$DEMO_WEB_PORT"
stop_pid "$state/web.pid"
WEB_API_PROXY_TARGET="http://127.0.0.1:$DEMO_API_PORT" \
  nohup npm --prefix "$root/web" run dev -- --host localhost --port "$DEMO_WEB_PORT" --strictPort \
  >"$state/web.log" 2>&1 &
remember_pid "$state/web.pid" $!
wait_http "http://localhost:$DEMO_WEB_PORT/" "the web dev server" "$state/web.log"

cat <<EOF

Datropix HR demo is up (synthetic data only).
  Web app        : http://localhost:$DEMO_WEB_PORT
  Sign-in        : Keycloak realm datropix, Arabic first — $theme
  Users          : tenant.admin (company OWNER, sets up TOTP at first sign-in) · employee.demo (employee)
  Passwords      : infra/docker/demo/.env  -> DEMO_TENANT_ADMIN_PASSWORD, DEMO_EMPLOYEE_PASSWORD (gitignored, local only)
  Mail catcher   : http://localhost:$DEMO_MAIL_PORT
  Keycloak admin : http://localhost:$DEMO_KC_PORT/admin  (user demo-admin, DEMO_KC_ADMIN_PASSWORD; this machine only)
  Logs           : infra/docker/demo/.state/{api,web,migrate}.log
  Stop + wipe    : bash scripts/demo-down.sh
EOF
