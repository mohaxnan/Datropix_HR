#!/bin/sh
# Acceptance test of the bootstrap-migrate IMAGE (T-0072; hint of issue 2026-12-09_0300) against a throwaway
# TLS Postgres. Needs only docker (POSIX sh: runs on a host or inside a docker:cli container with the socket).
#
#   backend/bins/bootstrap-migrate/tests/acceptance.sh <bootstrap-migrate image>
#
# Everything it creates is named dxhr-t0072-acc-* (own network, own container, no published port) and is
# removed at the end. All passwords are random per run (synthetic); none is ever printed.
#
# Proves: two runs (second = password rotation) succeed with exactly the step lines; rolpassword is a
# SCRAM-SHA-256 verifier and the new passwords log in; the log_statement=ddl server log holds no plaintext
# password; PG*/RUST_LOG/LOG_LEVEL in the environment change nothing; every login is TLS + SCRAM; any
# argument → exit 2; wrong CA / wrong host name / sslmode=disable fail; a server asking for md5, cleartext
# or trust gets no login at all (the SCRAM pre-check stops before any password is sent); a NON-superuser
# master (CREATEROLE CREATEDB, the RDS shape; T-0074) on a fresh server succeeds twice too.
set -eu

img="${1:?usage: acceptance.sh <bootstrap-migrate image>}"
here=$(cd "$(dirname "$0")" && pwd)
p=dxhr-t0072-acc
net="$p-net"; pg="$p-pg"; host=pg.t0072.test; db=datropix; master=dxmaster
pass=0; fail=0

rnd() { printf '%s%s' "$1" "$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')"; }
master_pw=$(rnd AccMaster)
u1=$(rnd AccUserA); w1=$(rnd AccWorkerA); m1=$(rnd AccMigratorA)
u2=$(rnd AccUserB); w2=$(rnd AccWorkerB); m2=$(rnd AccMigratorB)
url() { printf 'postgres://app_migrator:%s@%s:5432/%s?sslmode=%s' "$1" "${2:-$host}" "$db" "${3:-verify-full}"; }

cleanup() {
  docker rm -f "$pg" >/dev/null 2>&1 || true
  docker network rm "$net" >/dev/null 2>&1 || true
  docker image rm "$p/pg" "$p/client" "$p/client-rogue" >/dev/null 2>&1 || true
}
trap cleanup EXIT INT TERM
cleanup

ok() { pass=$((pass + 1)); echo "ok   $1"; }
bad() { fail=$((fail + 1)); echo "FAIL $1"; printf '%s\n' "$out" | sed 's/^/     /'; }
check() { if eval "$2"; then ok "$1"; else bad "$1"; fi; }

for target in pg client client-rogue; do
  docker build -q -f "$here/acceptance.Dockerfile" --build-arg "BOOTSTRAP_IMAGE=$img" \
    --target "$target" -t "$p/$target" "$here" >/dev/null
done

docker network create "$net" >/dev/null
# The server's superuser. Sections 1-7 also use it as the bootstrap master; section 8 uses a non-superuser.
su="$master"; su_pw="$master_pw"
start_pg() {
  docker run -d --name "$pg" --network "$net" --network-alias "$host" --network-alias "pg-other.t0072.test" \
    -e POSTGRES_USER="$su" -e POSTGRES_PASSWORD="$su_pw" -e POSTGRES_DB="$db" \
    "$p/pg" -c ssl=on -c ssl_cert_file=/certs/server.crt -c ssl_key_file=/certs/server.key \
    -c log_statement=ddl -c log_connections=on -c password_encryption=scram-sha-256 >/dev/null
  i=0
  until docker exec "$pg" pg_isready -q -h 127.0.0.1 -U "$su" -d "$db" 2>/dev/null; do
    i=$((i + 1)); [ "$i" -lt 90 ] || { echo "postgres did not start:"; docker logs "$pg" 2>&1 | tail -5; exit 1; }
    sleep 1
  done
}
start_pg

psql_admin() { docker exec "$pg" psql -U "$su" -d "$db" -v ON_ERROR_STOP=1 -Atc "$1"; }
pglog() { docker logs "$pg" 2>&1; }

# run <image> <user pw> <worker pw> <migrator pw> <url> [docker run args...] → $out, $code
run() {
  ri="$1"; ru="$2"; rw="$3"; rm_="$4"; rurl="$5"; shift 5
  set +e
  out=$(docker run --rm --network "$net" --read-only --cap-drop ALL --security-opt no-new-privileges \
    --user 65532:65532 -e APP_ENV=acceptance -e DB_MASTER_USER="$master" -e DB_MASTER_PASSWORD="$master_pw" \
    -e APP_USER_PASSWORD="$ru" -e APP_WORKER_PASSWORD="$rw" -e APP_MIGRATOR_PASSWORD="$rm_" \
    -e DATABASE_MIGRATOR_URL="$rurl" "$@" 2>&1)
  code=$?
  set -e
}
expected='config: ok
tls: ok
roles: ok
database: ok
passwords: ok
migrate: ok
bootstrap-migrate: ok'

# 1. first run, 2. second run = rotation (new passwords, new URL)
run "$p/client" "$u1" "$w1" "$m1" "$(url "$m1")" "$p/client"
check "first run: exit 0, exactly the step lines" '[ "$code" -eq 0 ] && [ "$out" = "$expected" ]'
run "$p/client" "$u2" "$w2" "$m2" "$(url "$m2")" "$p/client"
check "second run (rotation, idempotent): exit 0, same lines" '[ "$code" -eq 0 ] && [ "$out" = "$expected" ]'

out=$(psql_admin "SELECT count(*) FROM pg_authid WHERE rolname IN ('app_user','app_worker','app_migrator') AND rolpassword LIKE 'SCRAM-SHA-256\$4096:%'")
check "rolpassword of the 3 roles starts with SCRAM-SHA-256\$" '[ "$out" = 3 ]'
out=$(psql_admin "SELECT pg_get_userbyid(datdba) FROM pg_database WHERE datname = '$db'")
check "app database (created by the master) is now owned by app_migrator" '[ "$out" = app_migrator ]'
out=$(psql_admin "SELECT max(version) FROM _sqlx_migrations WHERE success")
check "migrations applied" '[ -n "$out" ] && [ "$out" -ge 1 ]'

# Through the network name, not 127.0.0.1 (the image's loopback pg_hba lines are `trust`).
login() { docker exec -e PGPASSWORD="$2" -e PGSSLMODE=require "$pg" psql -h "$host" -U "$1" -d "$db" \
  -Atc "SELECT current_user" 2>/dev/null || true; }
out=$(login app_user "$u2")
check "app_user logs in with the rotated password" '[ "$out" = app_user ]'
out=$(login app_worker "$w2")
check "app_worker logs in with the rotated password" '[ "$out" = app_worker ]'
out=$(login app_user "$u1")
check "the old app_user password no longer works" '[ -z "$out" ]'

# 3. libpq / log variables change nothing (same host, still verify-full, same output)
run "$p/client" "$u2" "$w2" "$m2" "$(url "$m2")" -e PGSSLMODE=disable -e PGHOST=elsewhere.invalid \
  -e PGHOSTADDR=10.255.255.1 -e PGPORT=1 -e PGUSER=postgres -e PGDATABASE=postgres -e PGPASSWORD=wrong \
  -e "PGOPTIONS=-c log_statement=all" -e PGSSLROOTCERT=/nonexistent -e PGSSLCERT=/nonexistent \
  -e RUST_LOG=trace -e LOG_LEVEL=trace -e SSL_CERT_FILE=/nonexistent "$p/client"
check "PG*/SSL*/RUST_LOG/LOG_LEVEL set: exit 0, same lines" '[ "$code" -eq 0 ] && [ "$out" = "$expected" ]'

# 4. arguments
run "$p/client" "$u2" "$w2" "$m2" "$(url "$m2")" "$p/client" migrate
check "an argument → exit 2, fixed line" '[ "$code" -eq 2 ] && [ "$out" = "bootstrap-migrate: failed (takes no arguments)" ]'

# 5. TLS really is verify-full; the URL cannot downgrade
run "$img" "$u2" "$w2" "$m2" "$(url "$m2")" "$img"
check "image's own RDS bundle loads (tls: ok) and does not trust the test CA → TLS failure, exit 1" '
  [ "$code" -eq 1 ] && printf "%s\n" "$out" | grep -qx "tls: ok" &&
  printf "%s\n" "$out" | grep -qx "roles: failed (TLS verify-full failed)"'
run "$p/client-rogue" "$u2" "$w2" "$m2" "$(url "$m2")" "$p/client-rogue"
check "CA that did not sign the server → roles fails on TLS, exit 1" '[ "$code" -eq 1 ] &&
  printf "%s\n" "$out" | grep -qx "roles: failed (TLS verify-full failed)"'
run "$p/client" "$u2" "$w2" "$m2" "$(url "$m2" pg-other.t0072.test)" "$p/client"
check "host name not in the certificate → TLS failure, exit 1" '[ "$code" -eq 1 ] &&
  printf "%s\n" "$out" | grep -qx "roles: failed (TLS verify-full failed)"'
run "$p/client" "$u2" "$w2" "$m2" "$(url "$m2" "$host" disable)" "$p/client"
check "sslmode=disable in the URL → config fails, exit 1" '[ "$code" -eq 1 ] &&
  printf "%s\n" "$out" | grep -q "^config: failed (DATABASE_MIGRATOR_URL sslmode must be verify-full"'

# 6. server asks for something other than SCRAM → no login happens at all. (`md5` is not in the list: for a
# role whose stored password is a SCRAM verifier the server itself switches md5 to SCRAM — still secure.)
hba=/var/lib/postgresql/data/pg_hba.conf
for method in password trust; do
  docker exec "$pg" sh -c "sed -i 's/^host all all all .*/host all all all $method/' $hba" >/dev/null
  psql_admin "SELECT pg_reload_conf()" >/dev/null; sleep 1
  before=$(pglog | grep -c "connection authorized: user=$master database=postgres application_name=bootstrap-migrate" || true)
  run "$p/client" "$u2" "$w2" "$m2" "$(url "$m2")" "$p/client"
  after=$(pglog | grep -c "connection authorized: user=$master database=postgres application_name=bootstrap-migrate" || true)
  check "pg_hba $method → roles refused before any password, exit 1, no login" '[ "$code" -eq 1 ] &&
    printf "%s\n" "$out" | grep -qx "roles: failed (server does not require SCRAM-SHA-256; refused)" &&
    [ "$before" = "$after" ]'
done
docker exec "$pg" sh -c "sed -i 's/^host all all all .*/host all all all scram-sha-256/' $hba" >/dev/null
psql_admin "SELECT pg_reload_conf()" >/dev/null

# 7. the server log (log_statement = ddl, log_connections = on)
log=$(pglog)
out=""
for secret in "$master_pw" "$u1" "$w1" "$m1" "$u2" "$w2" "$m2"; do
  case "$log" in *"$secret"*) out="a plaintext password is in the server log" ;; esac
done
check "server log holds no plaintext password" '[ -z "$out" ]'
# DDL logging was really on (roles.sql's GRANT is logged on every run) and no verifier reached the log either
# (the password step is a DO block with bind-parameter settings; log_statement logs top-level statements only).
out=$(printf '%s\n' "$log" | grep -c "GRANT app_definer TO app_migrator WITH INHERIT FALSE, SET TRUE" || true)
v=$(printf '%s\n' "$log" | grep -c "SCRAM-SHA-256\$4096:" || true)
check "DDL logging was on ($out roles.sql runs logged); no verifier in the log ($v)" '[ "$out" -ge 2 ] && [ "$v" -eq 0 ]'
out=$(printf '%s\n' "$log" | grep "connection authorized: .*application_name=bootstrap-migrate" | grep -vc "SSL enabled" || true)
n=$(printf '%s\n' "$log" | grep -c "connection authorized: .*application_name=bootstrap-migrate" || true)
check "every bootstrap-migrate login is TLS ($n logins)" '[ "$n" -ge 6 ] && [ "$out" -eq 0 ]'
out=$(printf '%s\n' "$log" | grep "connection authenticated:" | grep -Ec "method=(password|md5)" || true)
m=$(printf '%s\n' "$log" | grep -Ec "connection authenticated: identity=\"($master|app_migrator)\" method=scram-sha-256" || true)
check "no cleartext/md5 login at all; master + app_migrator logins are SCRAM ($m)" '[ "$out" -eq 0 ] && [ "$m" -ge "$n" ]'

# 8. NON-superuser master (T-0074, the RDS shape): LOGIN CREATEROLE CREATEDB, no SUPERUSER / REPLICATION /
# BYPASSRLS, owner of `postgres` and of the app database "the instance created"; the four roles do not exist
# yet. Fresh server, same host name. Two runs: create + rotation (idempotent re-run after 0001 closed the
# app database to everyone but app_user/app_worker/app_migrator).
docker rm -f "$pg" >/dev/null
start_pg
master=dxrds; master_pw=$(rnd AccRds)
# log_statement off for this one session: the master's password must not reach the server log.
docker exec "$pg" psql -U "$su" -d "$db" -v ON_ERROR_STOP=1 -q -c "SET log_statement = 'none'" \
  -c "CREATE ROLE $master LOGIN CREATEROLE CREATEDB PASSWORD '$master_pw'" \
  -c "ALTER DATABASE postgres OWNER TO $master" -c "ALTER DATABASE $db OWNER TO $master" >/dev/null
out=$(psql_admin "SELECT rolsuper OR rolreplication OR rolbypassrls FROM pg_roles WHERE rolname = '$master'")
check "non-superuser master: no SUPERUSER/REPLICATION/BYPASSRLS" '[ "$out" = f ]'
run "$p/client" "$u1" "$w1" "$m1" "$(url "$m1")" "$p/client"
check "non-superuser master, first run: exit 0, exactly the step lines" '[ "$code" -eq 0 ] && [ "$out" = "$expected" ]'
run "$p/client" "$u2" "$w2" "$m2" "$(url "$m2")" "$p/client"
check "non-superuser master, second run (rotation): exit 0, same lines" '[ "$code" -eq 0 ] && [ "$out" = "$expected" ]'
out=$(psql_admin "SELECT pg_get_userbyid(datdba) FROM pg_database WHERE datname = '$db'")
check "non-superuser master: app database now owned by app_migrator" '[ "$out" = app_migrator ]'
out=$(psql_admin "SELECT count(*) FROM pg_roles WHERE rolname IN ('app_migrator','app_user','app_worker','app_definer')
  AND NOT (rolsuper OR rolcreatedb OR rolcreaterole OR rolreplication OR rolbypassrls)
  AND rolcanlogin = (rolname <> 'app_definer')")
check "non-superuser master: the 4 roles exist with exactly the intended attributes" '[ "$out" = 4 ]'
out=$(psql_admin "SELECT count(*) FROM pg_auth_members WHERE member = '$master'::regrole
  AND roleid = 'app_migrator'::regrole AND (grantor = member OR set_option OR inherit_option)")
check "non-superuser master keeps no SET/INHERIT membership in app_migrator" '[ "$out" = 0 ]'
out=$(psql_admin "SELECT has_database_privilege('$master', 'postgres', 'CONNECT')::text
  || ',' || has_database_privilege('public', 'postgres', 'CONNECT')::text")
check "non-superuser master can still CONNECT to postgres; PUBLIC cannot" '[ "$out" = "true,false" ]'
out=$(psql_admin "SELECT max(version) FROM _sqlx_migrations WHERE success")
check "non-superuser master: migrations applied" '[ -n "$out" ] && [ "$out" -ge 1 ]'
out=$(login app_user "$u2")
check "non-superuser master: app_user logs in with the rotated password" '[ "$out" = app_user ]'
log=$(pglog); out=""
for secret in "$master_pw" "$u1" "$w1" "$m1" "$u2" "$w2" "$m2"; do
  case "$log" in *"$secret"*) out="a plaintext password is in the server log" ;; esac
done
check "non-superuser master: server log holds no plaintext password" '[ -z "$out" ]'

echo "acceptance: $pass passed, $fail failed"
[ "$fail" -eq 0 ]
