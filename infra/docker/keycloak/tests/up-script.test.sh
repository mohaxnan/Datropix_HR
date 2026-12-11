#!/usr/bin/env bash
# Tests up.sh (.env generation, never prints a password, refuses if .env is not gitignored) with a stub docker.
# Runs in a throwaway Alpine container, so it never touches your real .env:
#   docker run --rm -v "$PWD/infra/docker/keycloak:/src:ro" -v "$PWD/infra/docker/keycloak/tests:/t:ro" \
#     alpine:3.22 sh -c 'apk add -q bash && bash /t/up-script.test.sh'
set -u
apk add -q bash git >/dev/null
fail=0; ok() { echo "ok   $1"; }; ko() { echo "FAIL $1"; fail=1; }
mkdir -p /stub && printf '#!/bin/sh\necho "stub docker $*" >>/tmp/docker.log\n' >/stub/docker && chmod +x /stub/docker
export PATH=/stub:$PATH
setup() { rm -rf /r; mkdir -p /r/k; cp /src/up.sh /r/k/; git -C /r init -q; printf '%s\n' "$1" >/r/.gitignore; }

setup '.env'
out=$(bash /r/k/up.sh 2>&1); rc=$?
[ $rc -eq 0 ] && ok "run1 exit 0" || ko "run1 exit $rc: $out"
[ "$(grep -c '^generated ' <<<"$out")" -eq 6 ] && ok "6 values generated" || ko "generated count"
for v in KC_BOOTSTRAP_ADMIN_PASSWORD KC_DEMO_ADMIN_PASSWORD KC_DEMO_EMPLOYEE_PASSWORD KC_DB_PASSWORD KC_DEV_TEST_CLIENT_SECRET; do
  grep -Eq "^$v=[A-Za-z0-9]{24}$" /r/k/.env && ok "$v 24 alnum" || ko "$v format"
  val=$(grep "^$v=" /r/k/.env | cut -d= -f2); grep -q "$val" <<<"$out" && ko "$v printed" || ok "$v not printed"
done
grep -q '^KC_BOOTSTRAP_ADMIN_USERNAME=local-admin$' /r/k/.env && ok "admin username" || ko "admin username"
[ "$(stat -c %a /r/k/.env)" = 600 ] && ok ".env mode 600" || ko ".env mode $(stat -c %a /r/k/.env)"
[ "$(cut -d= -f2 /r/k/.env | sort | uniq -d | wc -l)" -eq 0 ] && ok "values distinct" || ko "duplicate values"
grep -q 'compose -f /r/k/docker-compose.yml up -d --wait' /tmp/docker.log && ok "compose up --wait called" || ko "compose call"
before=$(cat /r/k/.env); out2=$(bash /r/k/up.sh 2>&1)
[ "$(cat /r/k/.env)" = "$before" ] && ok "run2 keeps values" || ko "run2 changed .env"
grep -q '^generated ' <<<"$out2" && ko "run2 generated" || ok "run2 generated nothing"

# empty line filled, existing kept
printf 'KC_DB_PASSWORD=\nKC_DEMO_ADMIN_PASSWORD=keepmekeepme123\n' >/r/k/.env
bash /r/k/up.sh >/dev/null 2>&1
grep -q '^KC_DEMO_ADMIN_PASSWORD=keepmekeepme123$' /r/k/.env && ok "existing kept" || ko "existing lost"
grep -Eq '^KC_DB_PASSWORD=[A-Za-z0-9]{24}$' /r/k/.env && ok "empty filled" || ko "empty not filled"
[ "$(grep -c '^KC_DB_PASSWORD=' /r/k/.env)" -eq 1 ] && ok "no duplicate key" || ko "duplicate key"

# not ignored -> refuse, no .env, no docker call
setup 'nothing'; : >/tmp/docker.log
bash /r/k/up.sh >/dev/null 2>&1; rc=$?
[ $rc -ne 0 ] && ok "refuses when .env not gitignored" || ko "did not refuse"
[ ! -e /r/k/.env ] && ok "no .env written" || ko ".env written"
[ ! -s /tmp/docker.log ] && ok "docker not called" || ko "docker called"
exit $fail
