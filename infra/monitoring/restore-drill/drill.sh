#!/bin/sh
# Restore drill on the REAL schema (T-0015, T-0048): build a database exactly like a real server
# (bootstrap/roles.sql + every file in backend/migrations, as app_migrator), seed SYNTHETIC data
# through the real roles, back it up, restore it into a FRESH, empty PostgreSQL server, prove they
# match and that tenant isolation still holds.
#
# Run it with ONE command from the repo root (it mounts the right folders read-only):
#   sh infra/monitoring/restore-drill/run.sh
# Inside the container it needs: /drill (this folder), /migrations (backend/migrations),
# /bootstrap (backend/crates/db/bootstrap). Two throw-away servers on unix sockets, no network.
#
# It rehearses the logical path of the runbook (pg_dumpall --globals-only + pg_dump -Fc → pg_restore
# --create). The cloud path (RDS point-in-time restore / AWS Backup recovery point → new instance) is in
# ai-workspace/knowledge/runbooks/db-restore.md; the "after restore" checks below are the same.
#
# Migrations are applied with psql (one transaction per file, like the migrate binary) and recorded in
# _sqlx_migrations with sqlx's checksum (SHA-384 of the file), so the restored DB carries the same
# version table the app checks at start. Building the Rust migrate binary is not part of this drill.
set -eu

src=/tmp/src; dst=/tmp/dst; sock=/tmp
work=/tmp/drill; mkdir -p "$work"
dump=$work/datropix.dump
db=datropix
fail() { log "RESTORE DRILL: FAIL ($*)"; exit 1; }
log() { printf '%s %s\n' "$(date -u +%H:%M:%S)" "$*"; }
# psql against a server port ($1) as a login role ($2); rest = psql args.
pq() { port=$1; user=$2; shift 2; psql -X -q -v ON_ERROR_STOP=1 -h "$sock" -p "$port" -U "$user" "$@"; }
src_admin() { pq 5433 postgres "$@"; }
dst_admin() { pq 5434 postgres "$@"; }

for d in /drill /migrations /bootstrap; do [ -d "$d" ] || fail "missing mount $d (use run.sh)"; done
ls /migrations/[0-9][0-9][0-9][0-9]_*.sql >/dev/null 2>&1 || fail "no migration files in /migrations"

log "init two empty servers (source :5433, fresh target :5434)"
for dir in "$src" "$dst"; do
  initdb -D "$dir" -U postgres -A trust -E UTF8 --no-locale --no-instructions >/dev/null 2>&1
done
pg_ctl -D "$src" -o "-p 5433 -k $sock -c listen_addresses=''" -l "$work/src.log" -w start >/dev/null
pg_ctl -D "$dst" -o "-p 5434 -k $sock -c listen_addresses=''" -l "$work/dst.log" -w start >/dev/null

# ---------------------------------------------------------------- source: a real server, real schema
log "source: bootstrap roles (backend/crates/db/bootstrap/roles.sql) + app database owned by app_migrator"
src_admin -d postgres -f /bootstrap/roles.sql
src_admin -d postgres -c "CREATE DATABASE $db OWNER app_migrator"

log "source: apply every migration as app_migrator (one transaction per file)"
pq 5433 app_migrator -d "$db" -c "CREATE TABLE _sqlx_migrations (
    version BIGINT PRIMARY KEY, description TEXT NOT NULL,
    installed_on TIMESTAMPTZ NOT NULL DEFAULT now(), success BOOLEAN NOT NULL,
    checksum BYTEA NOT NULL, execution_time BIGINT NOT NULL)"
n_files=0
for f in /migrations/[0-9][0-9][0-9][0-9]_*.sql; do
  base=$(basename "$f" .sql); version=${base%%_*}; desc=$(echo "${base#*_}" | tr '_' ' ')
  t0=$(date +%s)
  pq 5433 app_migrator -d "$db" -1 -f "$f" >/dev/null
  # Bookkeeping as the admin: only a superuser may read the file bytes for the checksum.
  src_admin -d "$db" -v v="$version" -v d="$desc" -v p="$f" -v ms="$(( ($(date +%s) - t0) * 1000 ))" <<'SQL'
INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
VALUES (:'v'::bigint, :'d', true, sha384(pg_read_binary_file(:'p')), :'ms'::bigint * 1000000);
SQL
  n_files=$((n_files + 1)); log "  applied $base"
done

log "source: seed SYNTHETIC data through the real roles (app_user under RLS for tenant rows)"
src_admin -d "$db" -f /drill/synthetic-seed.sql >/dev/null

# ---------------------------------------------------------------- fingerprint (run as the admin)
# Everything a restore must bring back: every table's rows (count + ordered hash, tables found in the
# catalog, not from a list), roles + attributes + settings + memberships, database owner/ACL/settings,
# schema/table/column/function ACLs and owners, default privileges, RLS flags, policies, constraints,
# indexes, triggers, function bodies and settings, sequences, extensions.
fingerprint() {
  "$@" -d "$db" -At <<'SQL'
SELECT format('SELECT %L || count(*) || ''|'' || coalesce(md5(string_agg(t::text, '','' ORDER BY t::text)), ''-'') FROM %I.%I AS t',
              'data|' || n.nspname || '.' || c.relname || '|', n.nspname, c.relname)
FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE c.relkind IN ('r', 'p') AND n.nspname NOT IN ('pg_catalog', 'information_schema') AND n.nspname NOT LIKE 'pg\_toast%'
ORDER BY n.nspname, c.relname \gexec
SELECT 'role|' || rolname || '|super=' || rolsuper || ' inherit=' || rolinherit || ' createrole=' || rolcreaterole
       || ' createdb=' || rolcreatedb || ' login=' || rolcanlogin || ' repl=' || rolreplication
       || ' bypassrls=' || rolbypassrls || '|' || coalesce(array_to_string(rolconfig, ','), '')
FROM pg_roles WHERE rolname NOT LIKE 'pg\_%' AND rolname <> 'postgres' ORDER BY rolname;
SELECT 'member|' || r.rolname || '>' || m.rolname || '|admin=' || am.admin_option || ' inherit=' || am.inherit_option
       || ' set=' || am.set_option
FROM pg_auth_members am JOIN pg_roles r ON r.oid = am.roleid JOIN pg_roles m ON m.oid = am.member
WHERE m.rolname NOT LIKE 'pg\_%' ORDER BY 1;
SELECT 'database|' || datname || '|owner=' || pg_get_userbyid(datdba) || '|' || array_to_string(ARRAY(SELECT x::text FROM unnest(datacl) x ORDER BY 1), ' ')
FROM pg_database WHERE datname = current_database();
SELECT 'dbsetting|' || CASE WHEN setrole = 0 THEN '*' ELSE pg_get_userbyid(setrole) END || '|' || array_to_string(setconfig, ',')
FROM pg_db_role_setting WHERE setdatabase = (SELECT oid FROM pg_database WHERE datname = current_database()) ORDER BY 1;
SELECT 'schema|' || nspname || '|owner=' || pg_get_userbyid(nspowner) || '|' || array_to_string(ARRAY(SELECT x::text FROM unnest(nspacl) x ORDER BY 1), ' ')
FROM pg_namespace WHERE nspname NOT LIKE 'pg\_%' AND nspname <> 'information_schema' ORDER BY nspname;
-- relacl NULL = the owner's default rights: compared as acldefault(), because pg_dump writes nothing for
-- an ACL that equals the default (e.g. every grant revoked again, T-0091 `users`) and the restore then
-- has NULL. Same rights, different catalog text; any real difference still shows.
SELECT 'rel|' || c.oid::regclass || '|kind=' || c.relkind::text ||' owner=' || pg_get_userbyid(c.relowner)
       || ' rls=' || c.relrowsecurity || ' force=' || c.relforcerowsecurity || '|' || array_to_string(ARRAY(SELECT x::text FROM unnest(
            CASE WHEN c.relacl IS NULL AND c.relkind IN ('r', 'p', 'v', 'm', 'f', 'S')
                 THEN acldefault(CASE WHEN c.relkind = 'S' THEN 's' ELSE 'r' END::"char", c.relowner)
                 ELSE c.relacl END) x ORDER BY 1), ' ')
FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE n.nspname NOT IN ('pg_catalog', 'information_schema') AND n.nspname NOT LIKE 'pg\_toast%' ORDER BY 1;
SELECT 'column|' || a.attrelid::regclass || '.' || a.attname || '|' || format_type(a.atttypid, a.atttypmod)
       || ' notnull=' || a.attnotnull || ' default=' || coalesce(pg_get_expr(d.adbin, d.adrelid), '')
       || '|' || array_to_string(ARRAY(SELECT x::text FROM unnest(a.attacl) x ORDER BY 1), ' ')
FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid JOIN pg_namespace n ON n.oid = c.relnamespace
LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum
WHERE c.relkind IN ('r', 'p') AND a.attnum > 0 AND NOT a.attisdropped
  AND n.nspname NOT IN ('pg_catalog', 'information_schema') AND n.nspname NOT LIKE 'pg\_toast%' ORDER BY 1;
SELECT 'defacl|' || pg_get_userbyid(defaclrole) || '|' || coalesce(defaclnamespace::regnamespace::text, '*') || '|'
       || defaclobjtype::text ||'|' || array_to_string(ARRAY(SELECT x::text FROM unnest(defaclacl) x ORDER BY 1), ' ')
FROM pg_default_acl ORDER BY 1;
SELECT 'policy|' || schemaname || '.' || tablename || '|' || policyname || '|' || permissive || '|' || array_to_string(roles, ',')
       || '|' || cmd || '|' || coalesce(qual, '') || '|' || coalesce(with_check, '')
FROM pg_policies ORDER BY 1;
SELECT 'constraint|' || conrelid::regclass || '|' || conname || '|' || pg_get_constraintdef(oid)
FROM pg_constraint WHERE conrelid <> 0 AND connamespace NOT IN ('pg_catalog'::regnamespace, 'information_schema'::regnamespace) ORDER BY 1;
SELECT 'index|' || schemaname || '.' || indexname || '|' || indexdef FROM pg_indexes
WHERE schemaname NOT IN ('pg_catalog', 'information_schema') ORDER BY 1;
SELECT 'trigger|' || tgrelid::regclass || '|' || tgname || '|' || pg_get_triggerdef(oid) || '|enabled=' || tgenabled::text
FROM pg_trigger WHERE NOT tgisinternal ORDER BY 1;
SELECT 'function|' || p.oid::regprocedure || '|owner=' || pg_get_userbyid(p.proowner) || ' definer=' || p.prosecdef
       || ' volatile=' || p.provolatile::text ||'|' || coalesce(array_to_string(p.proconfig, ','), '') || '|'
       || array_to_string(ARRAY(SELECT x::text FROM unnest(p.proacl) x ORDER BY 1), ' ') || '|' || md5(pg_get_functiondef(p.oid))
FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
WHERE n.nspname NOT IN ('pg_catalog', 'information_schema') ORDER BY 1;
SELECT 'sequence|' || schemaname || '.' || sequencename || '|' || coalesce(last_value, 0) FROM pg_sequences ORDER BY 1;
SELECT 'extension|' || extname || '|' || extversion FROM pg_extension ORDER BY 1;
SQL
}

# ---------------------------------------------------------------- backup
log "backup: globals (roles, no passwords) + custom-format dump of the app database"
start=$(date +%s)
pg_dumpall -h "$sock" -p 5433 -U postgres --globals-only --no-role-passwords > "$work/globals.sql"
pg_dump -h "$sock" -p 5433 -U postgres -Fc -Z 6 -f "$dump" "$db"
log "  dump size: $(wc -c < "$dump") bytes, sha256 $(sha256sum "$dump" | cut -c1-16)…"

# ---------------------------------------------------------------- restore into the fresh server
log "restore into the fresh server"
test "$(dst_admin -d postgres -At -c "SELECT count(*) FROM pg_roles WHERE rolname LIKE 'app\_%'")" = 0 \
  || fail "target is not fresh"
# The admin role exists on every new server (on RDS: the master user) — skip it, replay the rest.
grep -Ev '^(CREATE|ALTER) ROLE postgres( |;)' "$work/globals.sql" > "$work/globals-app.sql"
dst_admin -d postgres -f "$work/globals-app.sql" >/dev/null
# Roles straight from the dump must already equal the source (before roles.sql re-asserts them).
role_fp() { "$@" -d postgres -At -c "SELECT rolname || rolsuper || rolinherit || rolcreaterole || rolcreatedb || rolcanlogin
  || rolreplication || rolbypassrls || coalesce(array_to_string(rolconfig, ','), '') FROM pg_roles
  WHERE rolname LIKE 'app\_%' ORDER BY 1"; }
[ "$(role_fp src_admin)" = "$(role_fp dst_admin)" ] || fail "roles from the globals dump differ"
# Runbook step: re-assert the roles with the bootstrap file (idempotent; also locks the postgres DB).
PGOPTIONS='-c client_min_messages=warning' dst_admin -d postgres -f /bootstrap/roles.sql
# --create: the database is created FROM the dump, with its owner, ACL (REVOKE ... FROM PUBLIC,
# CONNECT for the runtime roles) and settings. Restoring into a hand-made database would drop those.
pg_restore -h "$sock" -p 5434 -U postgres -d postgres --create --exit-on-error "$dump"
end=$(date +%s)

# Negative controls (review / self-test only; never set in a real drill): damage the RESTORED database
# and the drill must FAIL. DRILL_TAMPER_AT=restore (default) damages it before the fingerprint
# comparison; =checks damages it after, to prove each after-restore check bites on its own.
tamper() {
  if [ -n "${DRILL_TAMPER_SQL:-}" ] && [ "${DRILL_TAMPER_AT:-restore}" = "$1" ]; then
    log "NEGATIVE CONTROL ($1): $DRILL_TAMPER_SQL"
    dst_admin -d "$db" -c "$DRILL_TAMPER_SQL"
  fi
}
tamper restore

# ---------------------------------------------------------------- compare
log "compare source and restored fingerprints"
fingerprint src_admin > "$work/fp_src.txt"
fingerprint dst_admin > "$work/fp_dst.txt"
log "  $(wc -l < "$work/fp_dst.txt") fingerprint lines; row counts:"
grep '^data|' "$work/fp_dst.txt" | cut -d'|' -f2,3 | sed 's/^/    /'
diff "$work/fp_src.txt" "$work/fp_dst.txt" || fail "fingerprints differ"
tamper checks

# ---------------------------------------------------------------- after-restore checks (runbook)
log "check: roles (4 app roles, none SUPERUSER/BYPASSRLS/CREATEDB/CREATEROLE/REPLICATION)"
[ "$(dst_admin -d postgres -At -c "SELECT count(*) FROM pg_roles WHERE rolname IN ('app_migrator','app_user','app_worker','app_definer')
     AND NOT (rolsuper OR rolbypassrls OR rolcreatedb OR rolcreaterole OR rolreplication)")" = 4 ] || fail "roles"
[ "$(dst_admin -d postgres -At -c "SELECT has_database_privilege('public', '$db', 'CONNECT')")" = f ] \
  || fail "PUBLIC may connect to the restored database"

log "check: migration version = git ($n_files files)"
latest=$(ls /migrations/[0-9][0-9][0-9][0-9]_*.sql | sed 's#.*/##' | sort | tail -n 1 | cut -c1-4 | sed 's/^0*//')
got=$(dst_admin -d "$db" -At -c "SELECT count(*) || '|' || max(version) FROM _sqlx_migrations WHERE success")
[ "$got" = "$n_files|$latest" ] || fail "migration version table: '$got', expected '$n_files|$latest'"

log "check: every tenant table has ENABLE + FORCE RLS and the tenant_isolation policy"
tenant_tables=$(dst_admin -d "$db" -At -c "SELECT c.oid::regclass FROM pg_class c JOIN pg_attribute a ON a.attrelid = c.oid
  WHERE a.attname = 'tenant_id' AND c.relkind IN ('r','p') AND c.relnamespace = 'public'::regnamespace AND c.relrowsecurity ORDER BY 1")
bad=$(dst_admin -d "$db" -At -c "SELECT count(*) FROM pg_class c WHERE c.relkind IN ('r','p') AND c.relnamespace = 'public'::regnamespace
  AND EXISTS (SELECT 1 FROM pg_attribute a WHERE a.attrelid = c.oid AND a.attname = 'tenant_id')
  AND coalesce(obj_description(c.oid, 'pg_class'), '') NOT LIKE 'Global (ADR-0002 A1.1)%'
  AND (NOT c.relrowsecurity OR NOT c.relforcerowsecurity
       OR NOT EXISTS (SELECT 1 FROM pg_policy p WHERE p.polrelid = c.oid AND p.polname = 'tenant_isolation'))")
[ "$bad" = 0 ] || fail "$bad tenant table(s) without ENABLE+FORCE RLS / tenant_isolation"
[ -n "$tenant_tables" ] || fail "no tenant tables found"

log "check: app_user (real login, per-request transaction) sees only its own tenant"
tenants=$(dst_admin -d "$db" -At -c "SELECT id FROM tenants ORDER BY id")
as_user() { pq 5434 app_user -d "$db" -At "$@"; }
for tbl in $tenant_tables; do
  # No tenant set (NULLIF → NULL) → nothing visible.
  none=$(as_user -c "SELECT count(*) FROM $tbl")
  # Fixed text first, count last: CI's seeded tamper matches the prefix "<table>: rows visible with no tenant set".
  [ "$none" = 0 ] || fail "$tbl: rows visible with no tenant set ($none)"
  for t in $tenants; do
    expected=$(dst_admin -d "$db" -At -c "SELECT count(*) FROM $tbl WHERE tenant_id = '$t'")
    got=$(as_user -c "BEGIN" -c "SELECT set_config('app.tenant_id', '$t', true)" \
          -c "SELECT count(*) || '|' || count(*) FILTER (WHERE tenant_id <> '$t') FROM $tbl" -c "COMMIT" | tail -n 1)
    [ "$expected" -gt 0 ] || fail "$tbl: no seed rows for tenant $t (vacuous check)"
    [ "$got" = "$expected|0" ] || fail "$tbl, tenant $t: saw '$got', expected '$expected|0'"
  done
  log "  $tbl: each tenant sees exactly its own rows, none of the others; nothing without a tenant"
done

log "check: app_user cannot WRITE into another tenant (RLS WITH CHECK)"
t1=$(echo "$tenants" | sed -n 1p); t2=$(echo "$tenants" | sed -n 2p)
# A real membership of tenant 2: the row is valid in every way except the tenant, so only RLS can stop it.
m2=$(dst_admin -d "$db" -At -c "SELECT id FROM user_memberships WHERE tenant_id = '$t2' ORDER BY id LIMIT 1")
if as_user -c "BEGIN" -c "SELECT set_config('app.tenant_id', '$t1', true)" \
     -c "INSERT INTO demo_notes (tenant_id, author_membership_id, body) VALUES ('$t2', '$m2', 'x')" \
     -c "ROLLBACK" > "$work/write.out" 2>&1; then
  fail "cross-tenant INSERT was accepted"
fi
grep -q 'row-level security' "$work/write.out" || { cat "$work/write.out"; fail "cross-tenant INSERT failed for another reason"; }

log "check: global tables stay closed to app_user (no direct grants)"
for g in $(dst_admin -d "$db" -At -c "SELECT c.oid::regclass FROM pg_class c WHERE c.relkind = 'r'
             AND c.relnamespace = 'public'::regnamespace AND NOT c.relrowsecurity ORDER BY 1"); do
  if as_user -c "SELECT 1 FROM $g LIMIT 1" > "$work/global.out" 2>&1; then fail "app_user can read global table $g"; fi
  grep -q 'permission denied' "$work/global.out" || { cat "$work/global.out"; fail "$g: unexpected error"; }
done

log "check: SECURITY DEFINER doors still work after restore (owner + EXECUTE came back)"
[ "$(as_user -c "SELECT count(*) FROM auth_find_user(' USER-001@example.test ')")" = 1 ] || fail "auth_find_user"
[ "$(as_user -c "SELECT count(*) FROM auth_list_memberships('00000000-0000-4000-b000-000000000005')")" = 1 ] \
  || fail "auth_list_memberships (user 5: active tenant 2, suspended tenant 3 hidden)"
[ "$(as_user -c "SELECT count(*) FROM auth_resolve_session(sha256(convert_to('synthetic-session-token-1', 'UTF8')))")" = 1 ] \
  || fail "auth_resolve_session"
claim() { pq 5434 app_worker -d "$db" -At -c "SELECT count(*) FROM jobs_claim('restore-drill', ARRAY['sync.pull'], 5)"; }
[ "$(claim)" = 0 ] || fail "jobs_claim took a seeded job (all seeded jobs are due in year 2999)"
# Positive half: a job that IS due must be claimed (else "0" above could mean a broken door).
# Runs after the fingerprint compare, on the throw-away restored copy only.
as_user -c "BEGIN" -c "SELECT set_config('app.tenant_id', '$t1', true)" \
  -c "INSERT INTO jobs (tenant_id, kind, payload, run_at, max_attempts)
      VALUES ('$t1', 'sync.pull', '{\"synthetic\": true, \"due\": true}', now() - interval '1 minute', 1)" \
  -c "COMMIT" > /dev/null || fail "could not insert the due test job"
[ "$(claim)" = 1 ] || fail "jobs_claim did not claim exactly the one due job"

log "  backup+restore wall time: $((end - start)) s"
pg_ctl -D "$src" -m fast -w stop >/dev/null
pg_ctl -D "$dst" -m fast -w stop >/dev/null
log "RESTORE DRILL: PASS"
