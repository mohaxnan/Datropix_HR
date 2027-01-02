#!/usr/bin/env bash
# ONE-COMMAND LOCAL DEMO (T-0115, T-0132). LOCAL ONLY, SYNTHETIC DATA ONLY. Never prints a password.
#
#   bash scripts/demo-up.sh            # Git Bash on Windows (or scripts/demo-up.ps1), any bash on macOS/Linux
#   bash scripts/demo-down.sh          # stop everything + remove the volumes (clean data next time)
#
# What it does (re-running is safe; every step is idempotent):
#   1. generates the local passwords once into infra/docker/demo/.env (gitignored; refuses if it is not ignored)
#   2. builds the api, worker, migrate and demo-seed binaries (cargo; CARGO_TARGET_DIR is honoured)
#   3. starts the demo stack (infra/docker/demo/compose.yml): app Postgres, Keycloak 26.8.2 with the T-0104 realm
#      baseline + the datropix login theme (T-0095, only if web/keycloak-theme/datropix exists), mail catcher, storage
#   4. applies the migrations (backend/migrations, as app_migrator)
#   5. starts the worker (job queue: applies approval decisions, renders letter PDFs, daily alerts) in the background
#   6. rebuilds realm datropix when its file changed since the last set-up (T-0162: backup first, the demo users keep
#      their ids, they re-link an authenticator app), creates the six synthetic Keycloak users, reads the client secrets
#   7. seeds the synthetic company: seed.sql (company, legal entities, users), roles from the code registry,
#      40 employees, leave, attendance, payroll (last month LOCKED with payslips, this month a DRAFT), loans + EOS,
#      custody + discipline. Every seed binary refuses unless APP_ENV=local.
#   8. starts the api and the web dev server in the background (logs + pids in infra/docker/demo/.state/)
#
# Speed (T-0155). Default = debug binaries + the Vite dev server (good for changing code, slow to use).
#   --release           optimised binaries (cargo build --release) + the BUILT web app on `vite preview`
#                       (brotli/gzip, hashed assets cached for a year). Compiles locally: needs a strong machine.
#   --prebuilt <dir>    no compiling at all: the unzipped artifact `demo-bundle-windows-x64` of the GitHub workflow
#                       "release build + perf" (<dir>/bin/*.exe + <dir>/web/). cargo is not needed. Warns when the
#                       bundle was built from another commit than this checkout; STOPS when backend/web code differs
#                       (set DEMO_ALLOW_STALE_BUNDLE=1 to run anyway).
#   --fetch             like --prebuilt, but first downloads the bundle built for THIS checkout's commit with the
#                       GitHub CLI (gh, signed in) into infra/docker/demo/.state/bundle-<commit>/ (Windows only).
#                       Only perf.yml runs of a push to main of origin's repository; a docs-only commit uses the newest
#                       earlier main bundle with the same code (T-0162).
#
# After the api is up, infra/docker/demo/seed-modules.mjs seeds the newer screens THROUGH THE API as tenant.admin
# (work patterns + a published roster with one draft, tasks in every state, one custom request type); idempotent.
#
# Knobs (environment or infra/docker/demo/.env): DEMO_DB_PORT (55440), DEMO_KC_PORT (58280), DEMO_MAIL_PORT (58225),
# DEMO_API_PORT (58300), DEMO_WEB_PORT (5180), DEMO_S3_PORT (58333), DEMO_PROJECT (datropix-demo). Memory budget: README in infra/docker/demo.
set -euo pipefail

mode=debug
prebuilt=""
fetch=0
while [ $# -gt 0 ]; do
  case "$1" in
    --release) mode=release ;;
    --prebuilt)
      [ $# -ge 2 ] || { echo "demo-up: --prebuilt needs a folder" >&2; exit 2; }
      mode=prebuilt
      prebuilt="$2"
      shift
      ;;
    --prebuilt=*) mode=prebuilt; prebuilt="${1#--prebuilt=}" ;;
    --fetch) mode=prebuilt; prebuilt="" ; fetch=1 ;;
    -h | --help) sed -n '2,37p' "$0"; exit 0 ;;
    *) echo "demo-up: unknown option $1 (see --help)" >&2; exit 2 ;;
  esac
  shift
done

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
demo="$root/infra/docker/demo"
env_file="$demo/.env"
state="$demo/.state"
tenant_id=d3000000-0000-4000-a000-000000000001

say() { printf '==> %s\n' "$*"; }
die() { printf 'demo-up: %s\n' "$*" >&2; exit 1; }
# shellcheck source=scripts/demo-proc.sh
. "$root/scripts/demo-proc.sh"
wait_http() { # $1 url, $2 what, $3 log
  for _ in $(seq 1 180); do
    curl -fsS -o /dev/null "$1" 2>/dev/null && return 0
    sleep 1
  done
  tail -20 "$3" >&2
  die "$2 did not answer at $1"
}

tools=(docker node npm curl)
[ "$mode" = prebuilt ] || tools+=(cargo)
for tool in "${tools[@]}"; do
  command -v "$tool" >/dev/null 2>&1 || die "missing tool: $tool (see infra/docker/demo/README.md)"
done
# The paths whose code the bundle (binaries + built web app) and this checkout (seed.sql, keycloak-*.mjs,
# seed-modules.mjs, the realm files) must agree on. A difference elsewhere (docs, ai-workspace) never matters.
code_paths=(backend web packages infra/docker/demo infra/keycloak scripts/demo-up.sh)
same_code() { # $1 commit: true when it is in this clone and its code paths equal HEAD's
  git -C "$root" cat-file -e "${1}^{commit}" 2>/dev/null && git -C "$root" diff --quiet "$1" HEAD -- "${code_paths[@]}"
}
if [ "$fetch" = 1 ]; then
  # The artifact of .github/workflows/perf.yml ("release build + perf"), only from a push to main of THIS repository
  # (T-0162, backlog q391-1: never a pull-request run, never a fork). The run of this commit; when there is none (a
  # docs-only commit does not start perf.yml, q391-2) the newest earlier main run whose code paths equal this checkout.
  case "$(uname -s)" in MINGW* | MSYS* | CYGWIN*) ;; *) die "--fetch: the bundle is Windows x64 only; use --release here" ;; esac
  command -v gh >/dev/null 2>&1 || die "--fetch needs the GitHub CLI: install it (https://cli.github.com), run 'gh auth login', try again"
  head_sha="$(git -C "$root" rev-parse HEAD)"
  prebuilt="$state/bundle-${head_sha:0:12}"
  if [ ! -f "$prebuilt/BUILD-INFO.txt" ]; then
    origin_url="$(git -C "$root" remote get-url origin 2>/dev/null)" || die "--fetch: this clone has no 'origin' remote"
    repo_slug="$(printf '%s\n' "$origin_url" | sed -nE 's#^(https://github\.com/|git@github\.com:|ssh://git@github\.com/)([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+)$#\2#p')"
    repo_slug="${repo_slug%.git}"
    [ -n "$repo_slug" ] || die "--fetch: origin ($origin_url) is not a github.com repository"
    runs="$(gh run list --repo "$repo_slug" --workflow perf.yml --branch main --event push --status success --limit 50 \
      --json databaseId,headSha --jq '.[] | "\(.databaseId) \(.headSha)"')" \
      || die "--fetch: gh could not list the workflow runs of $repo_slug (gh auth status?)"
    run_id=""
    bundle_sha=""
    while read -r id sha; do # exact commit first
      [ "$sha" = "$head_sha" ] && { run_id="$id"; bundle_sha="$sha"; break; }
    done <<<"$runs"
    if [ -z "$run_id" ]; then
      while read -r id sha; do # newest first (gh lists newest first)
        [ -n "$sha" ] && same_code "$sha" && { run_id="$id"; bundle_sha="$sha"; break; }
      done <<<"$runs"
      [ -z "$run_id" ] || say "no bundle for ${head_sha:0:12} itself (docs-only commit?); using the one of ${bundle_sha:0:12}: same code"
    fi
    [ -n "$run_id" ] || die "--fetch: no successful 'release build + perf' run on main of $repo_slug for this code (${head_sha:0:12}).
  Wait for it (GitHub → Actions), or check out main again (git checkout main && git pull --ff-only) and repeat --fetch.
  Not on main yet (a branch): bash scripts/demo-up.sh --release (compiles here)"
    prebuilt="$state/bundle-${bundle_sha:0:12}"
    if [ ! -f "$prebuilt/BUILD-INFO.txt" ]; then
      say "downloading the demo bundle of run $run_id (commit ${bundle_sha:0:12})"
      rm -rf "$prebuilt"
      mkdir -p "$prebuilt"
      gh run download "$run_id" --repo "$repo_slug" --name demo-bundle-windows-x64 --dir "$prebuilt" \
        || die "--fetch: download failed (artifacts are kept 7 days: re-run the workflow with: gh run rerun $run_id --repo $repo_slug)"
    fi
    [ "$(sed -n 's/^commit=//p' "$prebuilt/BUILD-INFO.txt")" = "$bundle_sha" ] \
      || die "--fetch: the downloaded bundle does not say commit=$bundle_sha (delete $prebuilt and retry)"
  fi
fi
if [ "$mode" = prebuilt ]; then
  [ -d "$prebuilt" ] || die "--prebuilt: folder not found: $prebuilt"
  prebuilt="$(cd "$prebuilt" && pwd)"
  [ -f "$prebuilt/BUILD-INFO.txt" ] || die "--prebuilt: $prebuilt/BUILD-INFO.txt missing (unzip the whole artifact)"
fi
# `docker ps`, not `docker info`: the latter exits 0 on some versions when the engine is off.
docker ps >/dev/null 2>&1 || die "Docker is not running"

# --- 1. local passwords (once) -------------------------------------------------------------------------------------
if git -C "$root" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  git -C "$root" check-ignore -q "$env_file" || die "refusing: $env_file is not gitignored"
  git -C "$root" check-ignore -q "$state/x" || die "refusing: $state is not gitignored"
fi
umask 077
mkdir -p "$state"
touch "$env_file"
# 24 chars [A-Za-z0-9] (~142 bits): within the realm policy (12..64), no shell/URL special characters. The policy's
# blacklist filter refuses about 1 in 2,200 of them by chance: keycloak-setup.mjs then draws a new one (T-0292).
gen() { LC_ALL=C tr -dc 'A-Za-z0-9' </dev/urandom | head -c 24; }
set_if_missing() {
  if ! grep -Eq "^$1=.+" "$env_file"; then
    # The whole new file beside the old one, then a rename: a failed write (disk full) leaves the old file whole.
    if ! { awk -v empty="$1=" '$0 != empty' "$env_file" && printf '%s=%s\n' "$1" "$2"; } >"$env_file.tmp"; then
      rm -f "$env_file.tmp"
      die "$env_file could not be written (disk full?); it is unchanged"
    fi
    mv "$env_file.tmp" "$env_file"
    echo "generated $1"
  fi
}
for name in DEMO_POSTGRES_PASSWORD DEMO_APP_ROLE_PASSWORD DEMO_KC_DB_PASSWORD DEMO_KC_ADMIN_PASSWORD \
            DEMO_TENANT_ADMIN_PASSWORD DEMO_EMPLOYEE_PASSWORD DEMO_HR_PASSWORD DEMO_PAYROLL_PASSWORD \
            DEMO_MANAGER_PASSWORD DEMO_EMPLOYEE2_PASSWORD; do
  set_if_missing "$name" "$(gen)"
done
# Key pair of the local file storage (T-0111 F0).
set_if_missing DEMO_S3_ACCESS_KEY "$(gen)"
set_if_missing DEMO_S3_SECRET_KEY "$(gen)$(gen)"
set -a
# shellcheck disable=SC1090
. "$env_file"
set +a
DEMO_DB_PORT="${DEMO_DB_PORT:-55440}"
DEMO_KC_PORT="${DEMO_KC_PORT:-58280}"
DEMO_MAIL_PORT="${DEMO_MAIL_PORT:-58225}"
DEMO_API_PORT="${DEMO_API_PORT:-58300}"
DEMO_WEB_PORT="${DEMO_WEB_PORT:-5180}"
DEMO_S3_PORT="${DEMO_S3_PORT:-58333}"
export DEMO_DB_PORT DEMO_KC_PORT DEMO_MAIL_PORT DEMO_API_PORT DEMO_WEB_PORT DEMO_S3_PORT
# File storage settings the api and the worker inherit (T-0111; names: infra/docker/storage/README.md).
# Files also need a scanner and the local key: set per process below, next to APP_ENV=local (both programs refuse them elsewhere).
export FILES_S3_ENDPOINT="http://127.0.0.1:$DEMO_S3_PORT" FILES_S3_REGION=us-east-1 FILES_S3_BUCKET=datropix-files
export FILES_S3_ACCESS_KEY_ID="$DEMO_S3_ACCESS_KEY" FILES_S3_SECRET_ACCESS_KEY="$DEMO_S3_SECRET_KEY"
web_origin="http://localhost:$DEMO_WEB_PORT"
app_url="postgres://app_user:$DEMO_APP_ROLE_PASSWORD@127.0.0.1:$DEMO_DB_PORT/datropix"

# Docker on Windows needs C:/... paths; Git Bash converts them by itself, but not where MSYS_NO_PATHCONV is set (seed).
native() { if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else printf '%s' "$1"; fi; }
compose=(docker compose --env-file "$(native "$env_file")" -f "$(native "$demo/compose.yml")")
if [ -f "$root/web/keycloak-theme/datropix/login/theme.properties" ]; then
  compose+=(-f "$(native "$demo/compose.theme.yml")")
  theme="datropix theme (T-0095)"
else
  theme="Keycloak default theme (web/keycloak-theme/datropix not found)"
fi

# --- 2. binaries -----------------------------------------------------------------------------------------------------
seed_bins=(demo-seed-access demo-seed-people demo-seed-leave demo-seed-time demo-seed-payroll demo-seed-eos-loans
           demo-seed-custody-discipline demo-seed-payroll-lock)
exe=""
case "$(uname -s)" in MINGW* | MSYS* | CYGWIN*) exe=".exe" ;; esac
if [ "$mode" = prebuilt ]; then
  say "using prebuilt binaries from $prebuilt (no compiling)"
  bin_dir="$prebuilt/bin"
  built_from="$(sed -n 's/^commit=//p' "$prebuilt/BUILD-INFO.txt")"
  here="$(git -C "$root" rev-parse HEAD 2>/dev/null || echo unknown)"
  if [ "$built_from" != "$here" ]; then
    # The binaries (migrations, seeds) and the web app come from the bundle; seed.sql, keycloak-setup.mjs and
    # seed-modules.mjs from this checkout. Only a difference in that code matters (code_paths, above).
    if ! git -C "$root" cat-file -e "${built_from}^{commit}" 2>/dev/null; then
      differs="unknown (commit $built_from is not in this clone: git fetch origin)"
    elif same_code "$built_from"; then
      differs=""
    else
      differs="$(git -C "$root" diff --name-only "$built_from" HEAD -- "${code_paths[@]}" | wc -l | tr -d ' ') files"
    fi
    if [ -z "$differs" ]; then
      say "bundle built from ${built_from:0:12}, checkout is ${here:0:12}: only docs differ, fine"
    elif [ "${DEMO_ALLOW_STALE_BUNDLE:-0}" = 1 ]; then
      printf 'demo-up: WARNING: bundle (%s) and checkout (%s) differ in code: %s. Running anyway.\n' \
        "${built_from:0:12}" "${here:0:12}" "$differs" >&2
    else
      die "the bundle was built from ${built_from:0:12}, this checkout is ${here:0:12}; app code differs ($differs).
  Pick one:
    1. the bundle for this checkout (recommended):  bash scripts/demo-up.sh --fetch
    2. go back to the bundle's code:                git checkout $built_from   (then the same command again)
    3. run anyway (migrations or screens may not match): DEMO_ALLOW_STALE_BUNDLE=1 bash scripts/demo-up.sh --prebuilt <dir>"
    fi
  fi
else
  profile_args=()
  profile_dir=debug
  if [ "$mode" = release ]; then profile_args=(--release); profile_dir=release; fi
  say "building api + worker + migrate ($profile_dir; first run: several minutes, release longer)"
  bin_args=()
  for name in "${seed_bins[@]}"; do bin_args+=(--bin "$name"); done
  cargo build --quiet ${profile_args[@]+"${profile_args[@]}"} --manifest-path "$root/backend/Cargo.toml" -p api --bin api "${bin_args[@]}" \
    -p worker --bin worker -p db --bin migrate
  bin_dir="${CARGO_TARGET_DIR:-$root/backend/target}/$profile_dir"
fi
bin() { printf '%s/%s%s' "$bin_dir" "$1" "$exe"; }
for name in api worker migrate "${seed_bins[@]}"; do
  [ -x "$(bin "$name")" ] || die "binary $name not found under $bin_dir"
done

# Local dev key-encryption key (T-0117: identity numbers are field-encrypted, ADR-0013). Generated once into
# the gitignored state folder; local only (api and worker refuse SECRETS_KEK=local outside local/test).
kek_file="$state/dev-kek.key"
[ -s "$kek_file" ] || head -c 32 /dev/urandom | base64 >"$kek_file"

# --- 3. containers ---------------------------------------------------------------------------------------------------
say "starting containers (Keycloak's first boot can take a few minutes)"
"${compose[@]}" up -d --wait --wait-timeout 1500

# --- 4. migrations ---------------------------------------------------------------------------------------------------
say "applying migrations"
DATABASE_MIGRATOR_URL="postgres://app_migrator:$DEMO_APP_ROLE_PASSWORD@127.0.0.1:$DEMO_DB_PORT/datropix" \
  APP_ENV=local "$(bin migrate)" >"$state/migrate.log" 2>&1 || { tail -20 "$state/migrate.log" >&2; die "migrations failed.
  If the log says a migration was applied but is missing: this database was set up by a NEWER build than these
  binaries. Use the newer build (bash scripts/demo-up.sh --fetch on an updated checkout) or start clean with
  bash scripts/demo-down.sh (deletes the demo data) and run this again."; }

# --- 5. worker (background) ------------------------------------------------------------------------------------------
# Role app_worker (same generated password as every app role, infra/docker/postgres/init). It applies approval
# decisions (leave, corrections, payroll runs, loans, EOS, letters + their PDF, violations), step timeouts and the
# daily alert run; the payroll seed below waits for it. It also checks uploaded files (T-0111): FILES_SCANNER=test approves
# only the invented samples of the files crate.
say "starting the worker"
stop_proc "$state/worker.pid"
APP_ENV=local LOG_LEVEL=info WEB_ORIGIN="$web_origin" \
  DATABASE_URL="postgres://app_worker:$DEMO_APP_ROLE_PASSWORD@127.0.0.1:$DEMO_DB_PORT/datropix" \
  SECRETS_KEK=local SECRETS_LOCAL_KEK_FILE="$kek_file" FILES_SCANNER=test \
  nohup "$(bin worker)" >"$state/worker.log" 2>&1 &
remember_proc "$state/worker.pid" $! "$(bin worker)"
sleep 2
kill -0 "$(head -n 1 "$state/worker.pid")" 2>/dev/null || { tail -20 "$state/worker.log" >&2; die "the worker stopped"; }

# --- 6. Keycloak realm upgrade, users + client secrets ---------------------------------------------------------------
# T-0162: --import-realm skips an existing realm, so a demo made before a change of the realm file keeps the old sign-in
# settings. When the file differs from the one of the last good set-up: backup, rebuild the realm, the six demo users
# back with their ids (app link users.kc_subject is set once and never touched). Same file: nothing happens.
kc_base="http://localhost:$DEMO_KC_PORT"
realm_file="$root/infra/keycloak/realms/datropix-realm.json"
upgrade_args=(--env-file "$env_file" --kc "$kc_base" --realm-file "$realm_file" --state "$state")
node "$demo/keycloak-realm-upgrade.mjs" upgrade "${upgrade_args[@]}" -- "${compose[@]}" >/dev/null \
  || die "Keycloak realm upgrade stopped (see the lines above)"
say "Keycloak: six demo users + client secrets"
subs="$(node "$demo/keycloak-setup.mjs" "$env_file" "$kc_base" "$web_origin")"
# The realm now matches the file: remember its fingerprint (the next run with the same file does nothing).
node "$demo/keycloak-realm-upgrade.mjs" record --realm-file "$realm_file" --state "$state"
psql_subs=()
for key in admin employee hr payroll manager employee2; do
  value="$(printf '%s\n' "$subs" | sed -n "s/^${key}_sub=//p")"
  [ -n "$value" ] || die "Keycloak set-up returned no id for $key"
  psql_subs+=(-v "${key}_sub=$value")
done
set -a
# shellcheck disable=SC1090
. "$env_file"
set +a
issuer="$kc_base/realms/datropix"

# --- 7. synthetic data -----------------------------------------------------------------------------------------------
seed() { # $1 what, $2 binary, rest: arguments. Every seed binary refuses unless APP_ENV=local.
  local what="$1" name="$2"
  shift 2
  say "seeding $what"
  APP_ENV=local DEMO_TENANT_ID="$tenant_id" DATABASE_URL="$app_url" SECRETS_LOCAL_KEK_FILE="$kek_file" \
    DEMO_ADMIN_USER_ID=d3000000-0000-4000-b000-000000000001 DEMO_EMPLOYEE_USER_ID=d3000000-0000-4000-b000-000000000002 \
    DEMO_MANAGER_USER_ID=d3000000-0000-4000-b000-000000000005 \
    "$(bin "$name")" "$@" || die "$what: seed failed"
}
say "seeding the synthetic company"
# MSYS_NO_PATHCONV: Git Bash would otherwise rewrite the container path /demo/seed.sql into a Windows path.
MSYS_NO_PATHCONV=1 "${compose[@]}" exec -T db psql -q -U postgres -d datropix -v issuer="$issuer" "${psql_subs[@]}" \
  -f /demo/seed.sql
seed "roles from the permission registry + the six users' assignments (T-0132)" demo-seed-access roles
seed "40 synthetic employees (T-0117)" demo-seed-people
seed "leave: balances, past and pending requests (T-0118)" demo-seed-leave
seed "employee links of HR, payroll and the second employee (T-0132)" demo-seed-access links
seed "attendance: shifts, one month of punches, a pending correction (T-0120)" demo-seed-time
seed "payroll: pay components, last month's run calculated (T-0121)" demo-seed-payroll
seed "loans + end of service: 3 loans, one settlement draft (T-0122)" demo-seed-eos-loans
seed "custody + discipline: 6 assets (4 assigned), 3 approved violations (T-0124)" demo-seed-custody-discipline
seed "payroll: last month approved by the owner + LOCKED, this month a DRAFT (T-0132)" demo-seed-payroll-lock

# --- 8. api + web (background) ---------------------------------------------------------------------------------------
say "starting the api on 127.0.0.1:$DEMO_API_PORT"
stop_proc "$state/api.pid"
sleep 1
if curl -sS -m 3 -o /dev/null "http://127.0.0.1:$DEMO_API_PORT/health" 2>/dev/null; then
  die "port $DEMO_API_PORT is already in use: another (older) api still answers there; stop it first"
fi
APP_ENV=local LOG_LEVEL=info API_BIND_ADDR="127.0.0.1:$DEMO_API_PORT" \
  DATABASE_URL="$app_url" \
  OIDC_ISSUER="$issuer" OIDC_CLIENT_ID=datropix-api OIDC_CLIENT_SECRET="$DEMO_OIDC_CLIENT_SECRET" \
  OIDC_REDIRECT_URI="$web_origin/auth/callback" \
  KEYCLOAK_PROVISIONING_CLIENT_ID=datropix-provisioning \
  KEYCLOAK_PROVISIONING_CLIENT_SECRET="$DEMO_PROVISIONING_CLIENT_SECRET" \
  WEB_ORIGIN="$web_origin" \
  SECRETS_KEK=local SECRETS_LOCAL_KEK_FILE="$kek_file" FILES_SCANNER=test \
  nohup "$(bin api)" >"$state/api.log" 2>&1 &
remember_proc "$state/api.pid" $! "$(bin api)"
wait_http "http://127.0.0.1:$DEMO_API_PORT/health" "the api" "$state/api.log"

# --- 8b. newer screens through the api (shifts + roster, tasks, a custom request type) ---------------------------------
# A throwaway 15-minute session of tenant.admin (same row shape as .github/workflows/perf.yml), deleted right after.
say "seeding work patterns + roster, tasks and a custom request type (through the api)"
seed_token="$(node -e 'process.stdout.write(require("node:crypto").randomBytes(32).toString("base64url"))')"
session_sql() { # $1 SQL using :'token'
  printf '%s\n' "$1" | MSYS_NO_PATHCONV=1 "${compose[@]}" exec -T db \
    psql -q -v ON_ERROR_STOP=1 -U postgres -d datropix -v token="$seed_token" >/dev/null
}
session_sql "INSERT INTO sessions (token_hash, user_id, tenant_id, expires_at, authenticated_at, mfa_verified,
               idle_timeout_s, idle_expires_at, last_seen_at)
             VALUES (sha256(convert_to(:'token', 'UTF8')), 'd3000000-0000-4000-b000-000000000001', '$tenant_id',
               now() + interval '15 minutes', now(), true, 900, now() + interval '15 minutes', now());"
seed_status=0
DEMO_SEED_TOKEN="$seed_token" node "$demo/seed-modules.mjs" --base "http://127.0.0.1:$DEMO_API_PORT" \
  --origin "$web_origin" || seed_status=$?
session_sql "DELETE FROM sessions WHERE token_hash = sha256(convert_to(:'token', 'UTF8'));"
unset seed_token
[ "$seed_status" = 0 ] || die "seeding the newer screens failed (see the line above and $state/api.log)"

if [ ! -d "$root/node_modules/vite" ] && [ ! -d "$root/web/node_modules/vite" ]; then
  say "installing web dependencies (npm ci, once)"
  npm ci --prefix "$root" --no-audit --no-fund >"$state/npm-ci.log" 2>&1 || { tail -20 "$state/npm-ci.log" >&2; die "npm ci failed"; }
fi
stop_proc "$state/web.pid"
if [ "$mode" = debug ]; then
  say "starting the web dev server on $web_origin"
  web_kind="Vite dev server (debug)"
  WEB_API_PROXY_TARGET="http://127.0.0.1:$DEMO_API_PORT" \
    nohup npm --prefix "$root/web" run dev -- --host localhost --port "$DEMO_WEB_PORT" --strictPort \
    >"$state/web.log" 2>&1 &
else
  # T-0155: the built app on `vite preview` (compression + cache headers: infra/docker/demo/vite-preview.config.mjs).
  if [ "$mode" = prebuilt ]; then
    web_dist="$prebuilt/web"
    [ -f "$web_dist/index.html" ] || die "--prebuilt: $web_dist/index.html missing"
  else
    say "building the web app (vite build)"
    web_dist="$root/web/dist"
    npm run build --prefix "$root" --workspaces --if-present >"$state/web-build.log" 2>&1 \
      || { tail -20 "$state/web-build.log" >&2; die "web build failed"; }
  fi
  say "starting the built web app on $web_origin (vite preview)"
  web_kind="built web app, vite preview ($mode)"
  DEMO_WEB_DIST="$(native "$web_dist")" WEB_API_PROXY_TARGET="http://127.0.0.1:$DEMO_API_PORT" \
    nohup npm --prefix "$root/web" run preview -- --config "$(native "$demo/vite-preview.config.mjs")" \
    --host localhost --port "$DEMO_WEB_PORT" --strictPort >"$state/web.log" 2>&1 &
fi
remember_proc "$state/web.pid" $! "web:$DEMO_WEB_PORT:$root"
wait_http "$web_origin/" "the web server" "$state/web.log"

cat <<EOF

Datropix HR demo is up (synthetic data only).
  Web app        : $web_origin  ($web_kind; binaries: $mode)
  Sign-in        : Keycloak realm datropix, Arabic first — $theme
  Users          : tenant.admin   company OWNER (approves payroll + settlements; TOTP at first sign-in)
                   hr.demo        HR administrator (2nd approval step; TOTP at first sign-in)
                   payroll.demo   payroll officer (prepares + locks payroll runs)
                   manager.demo   line manager of every employee (1st approval step)
                   employee.demo  employee, own data only
                   employee2.demo second employee, own data only
  Passwords      : infra/docker/demo/.env  -> DEMO_<USER>_PASSWORD (gitignored, local only; see the README table)
  Newer screens  : shifts (4 patterns, published roster + 1 draft), tasks (every state), request type "Business trip"
  Mail catcher   : http://localhost:$DEMO_MAIL_PORT
  File storage   : http://127.0.0.1:$DEMO_S3_PORT  (private; check: bash infra/docker/storage/check.sh demo)
  Keycloak admin : http://localhost:$DEMO_KC_PORT/admin  (user demo-admin, DEMO_KC_ADMIN_PASSWORD; this machine only)
  Logs           : infra/docker/demo/.state/{api,worker,web,migrate}.log
  Stop + wipe    : bash scripts/demo-down.sh
EOF
