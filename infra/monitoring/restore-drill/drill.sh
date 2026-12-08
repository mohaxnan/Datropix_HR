#!/bin/sh
# Restore drill: back up a database, restore it into a FRESH, empty PostgreSQL server, prove they match.
# Runs fully inside one postgres container (two throw-away servers on unix sockets, no ports published):
#
#   docker run --rm --name dxhr-devops-restore-drill --user postgres \
#     -v "<repo>/infra/monitoring/restore-drill:/drill:ro" \
#     postgres:17.6-alpine@sha256:ef257d85f76e48da1c64832459b59fcaba1a4dac97bf5d7450c77753542eee94 \
#     sh /drill/drill.sh
#
# It rehearses the logical path of the runbook (pg_dump -Fc → pg_restore). The cloud path (RDS
# point-in-time restore / AWS Backup recovery point → new instance) is in
# ai-workspace/knowledge/runbooks/db-restore.md and is drilled on the first real apply.
set -eu

src=/tmp/src; dst=/tmp/dst; sock=/tmp
dump=/tmp/datropix.dump
db=datropix

log() { printf '%s %s\n' "$(date -u +%H:%M:%S)" "$*"; }
psql_src() { psql -X -q -v ON_ERROR_STOP=1 -h "$sock" -p 5433 -U postgres "$@"; }
psql_dst() { psql -X -q -v ON_ERROR_STOP=1 -h "$sock" -p 5434 -U postgres "$@"; }

log "init two empty servers (source :5433, fresh target :5434)"
initdb -D "$src" -U postgres -A trust -E UTF8 --no-locale --no-instructions >/dev/null 2>&1
initdb -D "$dst" -U postgres -A trust -E UTF8 --no-locale --no-instructions >/dev/null 2>&1
pg_ctl -D "$src" -o "-p 5433 -k $sock -c listen_addresses=''" -l /tmp/src.log -w start >/dev/null
pg_ctl -D "$dst" -o "-p 5434 -k $sock -c listen_addresses=''" -l /tmp/dst.log -w start >/dev/null

log "load synthetic data into source"
psql_src -d postgres -c "CREATE DATABASE $db"
psql_src -d "$db" -f /drill/synthetic-seed.sql

# Fingerprint: row counts + an ordered hash of every row + RLS flags + policies + grants + sequence state.
fingerprint() {
  "$@" -d "$db" -At <<'SQL'
SELECT 'tenants|'   || count(*) || '|' || md5(string_agg(t::text, ',' ORDER BY id)) FROM tenants t;
SELECT 'employees|' || count(*) || '|' || md5(string_agg(e::text, ',' ORDER BY id)) FROM employees e;
SELECT 'rls|' || relname || '|' || relrowsecurity || '|' || relforcerowsecurity
  FROM pg_class WHERE relnamespace = 'public'::regnamespace AND relkind = 'r' ORDER BY relname;
SELECT 'policy|' || tablename || '|' || policyname || '|' || qual || '|' || coalesce(with_check, '')
  FROM pg_policies ORDER BY tablename, policyname;
SELECT 'grant|' || table_name || '|' || grantee || '|' || string_agg(privilege_type, ',' ORDER BY privilege_type)
  FROM information_schema.role_table_grants WHERE grantee = 'app_user' GROUP BY table_name, grantee ORDER BY table_name;
SELECT 'seq|' || sequencename || '|' || coalesce(last_value, 0) FROM pg_sequences ORDER BY sequencename;
SQL
}

log "backup: globals (roles) + custom-format dump"
start=$(date +%s)
pg_dumpall -h "$sock" -p 5433 -U postgres --globals-only --no-role-passwords > /tmp/globals.sql
pg_dump -h "$sock" -p 5433 -U postgres -Fc -Z 6 -f "$dump" "$db"
log "dump size: $(wc -c < "$dump") bytes, sha256 $(sha256sum "$dump" | cut -c1-16)…"

log "restore into the fresh server"
# The fresh server must not already know the roles or the database (it is new).
test "$(psql_dst -d postgres -At -c "SELECT count(*) FROM pg_roles WHERE rolname = 'app_user'")" = 0
# The admin role exists on every new server (on RDS: the master user) — skip it, replay the rest.
grep -Ev '^(CREATE|ALTER) ROLE postgres( |;)' /tmp/globals.sql > /tmp/globals-app.sql
psql_dst -d postgres -f /tmp/globals-app.sql >/dev/null
psql_dst -d postgres -c "CREATE DATABASE $db"
pg_restore -h "$sock" -p 5434 -U postgres -d "$db" --exit-on-error "$dump"
end=$(date +%s)

log "compare source and restored fingerprints"
fingerprint psql_src > /tmp/fp_src.txt
fingerprint psql_dst > /tmp/fp_dst.txt
cat /tmp/fp_dst.txt | sed 's/^/  /'
if ! diff /tmp/fp_src.txt /tmp/fp_dst.txt; then
  log "RESTORE DRILL: FAIL (fingerprints differ)"; exit 1
fi

log "check tenant isolation still works after restore (as app_user, tenant 2)"
visible=$(psql_dst -d "$db" -At -c "SET ROLE app_user; SET app.tenant_id = '2'; SELECT count(*) FROM employees;" | tail -n 1)
other=$(psql_dst -d "$db" -At -c "SET ROLE app_user; SET app.tenant_id = '2'; SELECT count(*) FROM employees WHERE tenant_id <> 2;" | tail -n 1)
expected=$(psql_dst -d "$db" -At -c "SELECT count(*) FROM employees WHERE tenant_id = 2;")
log "  tenant 2 sees $visible rows (expected $expected), rows of other tenants visible: $other"
[ "$visible" = "$expected" ] && [ "$other" = 0 ] || { log "RESTORE DRILL: FAIL (RLS)"; exit 1; }

log "  backup+restore wall time: $((end - start)) s"
pg_ctl -D "$src" -m fast -w stop >/dev/null
pg_ctl -D "$dst" -m fast -w stop >/dev/null
log "RESTORE DRILL: PASS"
