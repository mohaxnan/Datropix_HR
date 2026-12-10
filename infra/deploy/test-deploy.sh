#!/usr/bin/env bash
# Offline tests for infra/deploy/deploy.sh (T-0053): the real code path runs against stub `aws`, `docker`
# and `curl` commands put first on PATH — no AWS account, no network, no credentials. Needs bash + jq.
# Usage: infra/deploy/test-deploy.sh      (run from anywhere; CI job `iac` runs it)
# shellcheck disable=SC2034 # code / start_line / first_roll / all are read inside the eval'd check expressions
set -uo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
deploy="$here/deploy.sh"
pass=0; failn=0
SM_ARN="arn:aws:states:me-central-1:000000000000:stateMachine:dxhr-staging-bootstrap-migrate"
REG=000000000000.dkr.ecr.me-central-1.amazonaws.com
PIN_TD="arn:aws:ecs:me-central-1:000000000000:task-definition/dxhr-staging-bootstrap-migrate:3"
# The exact repository path the release flow pins (infra/deploy/README.md § New-release migrations, T-0075).
PIN_IMAGE="$REG/dxhr-staging/bootstrap-migrate@sha256:$(printf 'c%.0s' {1..64})"
MIG_A="$(printf 'a%.0s' {1..64})"; MIG_B="$(printf 'b%.0s' {1..64})"

# ---------- stubs ----------
stubs="$(mktemp -d)"
trap 'rm -rf "$stubs"' EXIT

cat > "$stubs/aws" <<'STUB'
#!/usr/bin/env bash
# Records every call in $STUB_LOG and answers like the AWS CLI would with the given --query.
printf 'aws %s\n' "$*" >> "$STUB_LOG"
case "$1 $2" in
  "ecr get-login-password") echo "stub-token" ;;
  "stepfunctions start-execution") echo "arn:aws:states:me-central-1:000000000000:execution:dxhr-staging-bootstrap-migrate:x" ;;
  "stepfunctions describe-execution")
    n=$(cat "$STUB_DIR/sfn_polls" 2>/dev/null || echo 0); n=$((n + 1)); echo "$n" > "$STUB_DIR/sfn_polls"
    if [ "$n" -lt 2 ]; then echo RUNNING; else echo "${STUB_SFN_FINAL:-SUCCEEDED}"; fi ;;
  "stepfunctions describe-state-machine")
    jq -cn --arg td "$STUB_PIN_TD" '{StartAt: "RunBootstrapMigrate", States: {RunBootstrapMigrate: {Type: "Task",
      Resource: "arn:aws:states:::ecs:runTask.sync", Parameters: {TaskDefinition: $td}}}}' ;;
  "ecs describe-task-definition")
    fam=""; while [ $# -gt 0 ]; do [ "$1" = "--task-definition" ] && fam="$2"; shift; done
    if [[ $fam == *bootstrap-migrate* ]]; then # the pinned bootstrap revision (T-0069 migration guard)
      # T-0073 m1 knobs: STUB_PIN_TD_ANSWER = the taskDefinitionArn answered (default: the one asked for);
      # STUB_PIN_CONTAINERS = the containerDefinitions JSON (default: one container "bootstrap-migrate").
      jq -n --arg arn "${STUB_PIN_TD_ANSWER:-$fam}" --arg img "$STUB_PIN_IMAGE" \
        --argjson cds "${STUB_PIN_CONTAINERS:-null}" '{taskDefinitionArn: $arn,
        family: "dxhr-staging-bootstrap-migrate", revision: 3,
        containerDefinitions: ($cds // [{name: "bootstrap-migrate", image: $img, user: "65532:65532"}])}'
      exit 0
    fi
    svc="${fam##*-}"
    jq -n --arg fam "$fam" --arg svc "$svc" --arg user "${STUB_TD_USER:-65532:65532}" '{
      taskDefinitionArn: "arn:aws:ecs:me-central-1:000000000000:task-definition/\($fam):7", revision: 7,
      status: "ACTIVE", family: $fam, registeredAt: "x", registeredBy: "x", compatibilities: ["FARGATE"],
      requiresAttributes: [], executionRoleArn: "arn:aws:iam::000000000000:role/\($fam)-exec",
      containerDefinitions: [{ name: $svc, image: "old:bootstrap", user: $user,
        environment: [{name: "APP_ENV", value: "staging"}, {name: "APP_VERSION", value: "old"}],
        secrets: [{name: "DATABASE_URL", valueFrom: "arn:aws:secretsmanager:me-central-1:000000000000:secret:dxhr-staging/app/database-url"}] }]
    }' ;;
  "ecs register-task-definition")
    f=""; while [ $# -gt 0 ]; do [ "$1" = "--cli-input-json" ] && f="${2#file://}"; shift; done
    fam=$(jq -r .family "$f"); cp "$f" "$STUB_DIR/registered-$fam.json"
    echo "arn:aws:ecs:me-central-1:000000000000:task-definition/$fam:8" ;;
  *) : ;;
esac
STUB

cat > "$stubs/docker" <<'STUB'
#!/usr/bin/env bash
printf 'docker %s\n' "$*" >> "$STUB_LOG"
[ "$1" = "login" ] && cat >/dev/null
[ "$1" = "pull" ] && exit "${STUB_PULL_EXIT:-0}"
if [ "$1 $2" = "image inspect" ]; then # only the migrations label is asked for in deploy.sh
  case "$3" in
    dxhr/worker:*) echo "${STUB_WORKER_MIG-$STUB_REL_MIG}" ;;
    dxhr/bootstrap-migrate:*) echo "${STUB_BOOT_MIG-$STUB_REL_MIG}" ;;
    dxhr/*) echo "$STUB_REL_MIG" ;;
    *) echo "$STUB_PIN_MIG" ;;
  esac
fi
exit 0
STUB

cat > "$stubs/curl" <<'STUB'
#!/usr/bin/env bash
printf 'curl %s\n' "$*" >> "$STUB_LOG"
printf '{"status":"OK","database":"OK","version":"%s"}\n' "${STUB_HEALTH_VERSION:-}"
STUB

# DRY_RUN must not call any of these: they fail loudly.
mkdir -p "$stubs/deny"
for c in aws docker curl; do printf '#!/bin/sh\necho "DRY_RUN called %s" >&2\nexit 99\n' "$c" > "$stubs/deny/$c"; done
chmod +x "$stubs"/aws "$stubs"/docker "$stubs"/curl "$stubs"/deny/*

# ---------- runner ----------
# run_deploy <path-prefix> <env> <tag> [VAR=value ...] → sets $out, $code, $log, $sdir
run_deploy() {
  local pathpre="$1" envn="$2" tg="$3"; shift 3
  sdir="$(mktemp -d)"; log="$sdir/calls.log"; : > "$log"
  out=$(env PATH="$pathpre:$PATH" STUB_LOG="$log" STUB_DIR="$sdir" POLL_SECONDS=0 \
        AWS_REGION=me-central-1 ECR_REGISTRY="$REG" \
        WEB_BUCKET=b CF_DISTRIBUTION_ID=E123 BOOTSTRAP_STATE_MACHINE_ARN="$SM_ARN" \
        API_BASE_URL=https://api.staging.example.test WEB_DIST="$sdir/no-web" \
        HEALTH_TIMEOUT_SECONDS=2 STUB_HEALTH_VERSION="$tg" \
        STUB_PIN_TD="$PIN_TD" STUB_PIN_IMAGE="$PIN_IMAGE" STUB_REL_MIG="$MIG_A" STUB_PIN_MIG="$MIG_A" "$@" \
        bash "$deploy" "$envn" "$tg" 2>&1)
  code=$?
}
ok()  { pass=$((pass + 1)); echo "ok   $1"; }
bad() { failn=$((failn + 1)); echo "FAIL $1"; echo "$out" | sed 's/^/     /'; echo "     --- calls:"; sed 's/^/     /' "$log"; }
check() { if eval "$2"; then ok "$1"; else bad "$1"; fi; rm -rf "$sdir"; }

SHA=0123456789abcdef0123456789abcdef01234567

# 1. happy path: order, no input/overrides, image + APP_VERSION swapped, user kept, version checked
run_deploy "$stubs" staging "$SHA"
start_line=$(grep -n 'stepfunctions start-execution' "$log" | head -1 | cut -d: -f1)
first_roll=$(grep -n 'ecs update-service' "$log" | head -1 | cut -d: -f1)
check "happy path deploys and verifies /health version" '
  [ "$code" -eq 0 ] &&
  [ -n "$start_line" ] && [ -n "$first_roll" ] && [ "$start_line" -lt "$first_roll" ] &&
  [ "$(grep -c "ecs update-service" "$log")" -eq 2 ] &&
  ! grep -q -- "--input" "$log" && ! grep -qi "overrides" "$log" && ! grep -q "run-task" "$log" &&
  jq -e --arg img "000000000000.dkr.ecr.me-central-1.amazonaws.com/dxhr-staging/api:$SHA" --arg v "$SHA" "
    .containerDefinitions[0].image == \$img and .containerDefinitions[0].user == \"65532:65532\"
    and ([.containerDefinitions[0].environment[] | select(.name == \"APP_VERSION\")] == [{name: \"APP_VERSION\", value: \$v}])
    and (.containerDefinitions[0].environment | any(.name == \"APP_ENV\"))
    and (has(\"revision\") | not) and (has(\"taskDefinitionArn\") | not)" "$sdir/registered-dxhr-staging-api.json" >/dev/null &&
  [ -f "$sdir/registered-dxhr-staging-worker.json" ] &&
  grep -q "/health reports version $SHA" <<<"$out"'

# 1b. T-0075: the bootstrap image is pushed with the release (exact pin path) but NEVER rolled
run_deploy "$stubs" staging "$SHA"
check "bootstrap-migrate image pushed to <registry>/dxhr-staging/bootstrap-migrate:<tag>, never registered or rolled" '
  [ "$code" -eq 0 ] &&
  grep -qx "docker tag dxhr/bootstrap-migrate:$SHA $REG/dxhr-staging/bootstrap-migrate:$SHA" "$log" &&
  grep -qx "docker push --quiet $REG/dxhr-staging/bootstrap-migrate:$SHA" "$log" &&
  [ "$(grep -c "^docker push " "$log")" -eq 3 ] &&
  ! ls "$sdir"/registered-*bootstrap* >/dev/null 2>&1 &&
  ! grep -q "update-service .*bootstrap" "$log" &&
  ! grep -q "describe-task-definition --task-definition dxhr-staging-bootstrap-migrate " "$log" &&
  ! grep -q "services-stable .*bootstrap" "$log" &&
  [ "$(grep -c "ecs update-service" "$log")" -eq 2 ] &&
  grep -q "pin candidate for a migration change: bootstrap_migrate_image = $REG/dxhr-staging/bootstrap-migrate@sha256:" <<<"$out"'

run_deploy "$stubs/deny" staging "$SHA" DRY_RUN=1 SERVICES="api worker bootstrap-migrate"
check "SERVICES naming bootstrap-migrate → exit 2 (never rolled as a service)" '
  [ "$code" -eq 2 ] && grep -q "never rolled as a service" <<<"$out"'

run_deploy "$stubs/deny" staging "$SHA" DRY_RUN=1 SERVICES="api ../x"
check "SERVICES with an invalid name → exit 2" '[ "$code" -eq 2 ]'

# 2. logs never show the task definition (secret ARNs) or the ECR login token
run_deploy "$stubs" staging "$SHA"
check "output holds no task-definition JSON and no login token" '
  [ "$code" -eq 0 ] && ! grep -q "valueFrom" <<<"$out" && ! grep -q "stub-token" <<<"$out"'

# 3. a failed migration stops the release before any service changes
run_deploy "$stubs" staging "$SHA" STUB_SFN_FINAL=FAILED
check "bootstrap FAILED → exit 1, no task definition registered, no service rolled" '
  [ "$code" -ne 0 ] && ! grep -q "register-task-definition" "$log" && ! grep -q "update-service" "$log" &&
  grep -q "bootstrap-migrate ended FAILED" <<<"$out"'

run_deploy "$stubs" staging "$SHA" STUB_SFN_FINAL=TIMED_OUT
check "bootstrap TIMED_OUT → exit 1, no service rolled" '[ "$code" -ne 0 ] && ! grep -q "update-service" "$log"'

# 3b. migration guard (T-0069): the pinned bootstrap image must carry the release's migration set.
# nothing_changed: no state machine started, no task definition registered, no service rolled. (The image push
# before the guard is allowed: immutable tags, nothing runs them; the Terraform PR needs them in ECR.)
nothing_changed='! grep -q "start-execution" "$log" &&
  ! grep -q "register-task-definition" "$log" && ! grep -q "update-service" "$log"'

run_deploy "$stubs" staging "$SHA"
sm_line=$(grep -n 'stepfunctions describe-state-machine' "$log" | head -1 | cut -d: -f1)
pull_line=$(grep -n "docker pull --quiet --platform linux/amd64 $PIN_IMAGE" "$log" | head -1 | cut -d: -f1)
push_line=$(grep -n 'docker push' "$log" | tail -1 | cut -d: -f1)
start_line=$(grep -n 'stepfunctions start-execution' "$log" | head -1 | cut -d: -f1)
check "guard match → pushes, then reads the pinned revision + image BEFORE the state machine starts, then migrates and rolls" '
  [ "$code" -eq 0 ] && [ -n "$sm_line" ] && [ -n "$pull_line" ] && [ -n "$push_line" ] && [ -n "$start_line" ] &&
  [ "$push_line" -lt "$sm_line" ] && [ "$sm_line" -lt "$pull_line" ] && [ "$pull_line" -lt "$start_line" ] &&
  grep -q "describe-task-definition --task-definition $PIN_TD " "$log" &&
  [ "$(grep -c "ecs update-service" "$log")" -eq 2 ] &&
  grep -q "same migration set" <<<"$out"'

run_deploy "$stubs" staging "$SHA" STUB_PIN_MIG="$MIG_B"
check "guard mismatch (release adds a migration) → exit 1, images pushed but nothing started/registered/rolled" '
  [ "$code" -ne 0 ] && '"$nothing_changed"' && [ "$(grep -c "docker push" "$log")" -eq 3 ] &&
  grep -q "docker push --quiet $REG/dxhr-staging/bootstrap-migrate:$SHA" "$log" &&
  grep -q "migration guard: release migration set aaaaaaaaaaaa differs" <<<"$out"'

run_deploy "$stubs" staging "$SHA" STUB_REL_MIG="<no value>"
check "guard: release image without migrations label → exit 1, nothing changed" '
  [ "$code" -ne 0 ] && '"$nothing_changed"' && grep -q "has no valid org.datropix.migrations.sha256 label" <<<"$out"'

run_deploy "$stubs" staging "$SHA" STUB_WORKER_MIG="$MIG_B"
check "guard: api and worker images disagree on their migration set → exit 1, nothing changed" '
  [ "$code" -ne 0 ] && '"$nothing_changed"' && grep -q "disagree" <<<"$out"'

run_deploy "$stubs" staging "$SHA" STUB_BOOT_MIG="$MIG_B"
check "guard: the pushed bootstrap image disagrees with api/worker → exit 1, nothing changed (T-0075)" '
  [ "$code" -ne 0 ] && '"$nothing_changed"' && grep -q "disagree" <<<"$out"'

run_deploy "$stubs" staging "$SHA" STUB_BOOT_MIG="<no value>"
check "guard: the pushed bootstrap image has no migrations label → exit 1, nothing changed (T-0075)" '
  [ "$code" -ne 0 ] && '"$nothing_changed"' && grep -q "dxhr/bootstrap-migrate:$SHA has no valid" <<<"$out"'

run_deploy "$stubs" staging "$SHA" STUB_PIN_MIG="<no value>"
check "guard: pinned bootstrap image without label → exit 1, nothing changed" '
  [ "$code" -ne 0 ] && '"$nothing_changed"' && grep -q "pinned bootstrap image .* has no valid" <<<"$out"'

run_deploy "$stubs" staging "$SHA" STUB_PIN_TD="arn:aws:ecs:me-central-1:000000000000:task-definition/dxhr-staging-bootstrap-migrate"
check "guard: state machine names a family without revision → exit 1, nothing changed" '
  [ "$code" -ne 0 ] && '"$nothing_changed"' && grep -q "pinned dxhr-staging-bootstrap-migrate revision" <<<"$out"'

run_deploy "$stubs" staging "$SHA" STUB_PIN_TD="arn:aws:ecs:me-central-1:000000000000:task-definition/dxhr-staging-api:7"
check "guard: state machine runs another family → exit 1, nothing changed" '
  [ "$code" -ne 0 ] && '"$nothing_changed"

run_deploy "$stubs" staging "$SHA" STUB_PIN_IMAGE="public.ecr.aws/x/migrate:1"
check "guard: pinned image outside ECR_REGISTRY → exit 1, never pulled, nothing changed" '
  [ "$code" -ne 0 ] && '"$nothing_changed"' && ! grep -q "docker pull" "$log" && grep -q "not in $REG" <<<"$out"'

run_deploy "$stubs" staging "$SHA" STUB_PULL_EXIT=1
check "guard: pinned image cannot be pulled → exit 1, nothing changed" '
  [ "$code" -ne 0 ] && '"$nothing_changed"' && grep -q "cannot pull" <<<"$out"'

# T-0073 m1: one test per guard branch that the cases above leave unlocked (claude-qa #107 m1). Each one passes
# the other checks, so removing the named check turns it green → red test.
# (a) ARN prefix part: a staging deploy whose state machine pins the PRODUCTION bootstrap family
run_deploy "$stubs" staging "$SHA" STUB_PIN_TD="arn:aws:ecs:me-central-1:000000000000:task-definition/dxhr-production-bootstrap-migrate:3"
check "guard m1(a): staging state machine pins dxhr-production-bootstrap-migrate → exit 1, never read, nothing changed" '
  [ "$code" -ne 0 ] && '"$nothing_changed"' && ! grep -q "describe-task-definition" "$log" &&
  grep -q "pinned dxhr-staging-bootstrap-migrate revision" <<<"$out"'

# (b) ARN region part: same family, another region
run_deploy "$stubs" staging "$SHA" STUB_PIN_TD="arn:aws:ecs:eu-west-1:000000000000:task-definition/dxhr-staging-bootstrap-migrate:3"
check "guard m1(b): pinned revision in another region → exit 1, never read, nothing changed" '
  [ "$code" -ne 0 ] && '"$nothing_changed"' && ! grep -q "describe-task-definition" "$log" &&
  grep -q "pinned dxhr-staging-bootstrap-migrate revision" <<<"$out"'

# (c) taskDefinitionArn filter: ECS answers another revision than the one pinned
run_deploy "$stubs" staging "$SHA" STUB_PIN_TD_ANSWER="${PIN_TD%:3}:4"
check "guard m1(c): describe-task-definition answers another revision → exit 1, never pulled, nothing changed" '
  [ "$code" -ne 0 ] && '"$nothing_changed"' && ! grep -q "docker pull" "$log" && grep -q "not in $REG" <<<"$out"'

# (d) container name filter: the only container has another name
run_deploy "$stubs" staging "$SHA" STUB_PIN_CONTAINERS="[{\"name\":\"other\",\"image\":\"$PIN_IMAGE\"}]"
check "guard m1(d): pinned revision has no container named bootstrap-migrate → exit 1, never pulled, nothing changed" '
  [ "$code" -ne 0 ] && '"$nothing_changed"' && ! grep -q "docker pull" "$log" && grep -q "not in $REG" <<<"$out"'

# (e) container count: two containers named bootstrap-migrate (which image runs is ambiguous)
run_deploy "$stubs" staging "$SHA" STUB_PIN_CONTAINERS="[{\"name\":\"bootstrap-migrate\",\"image\":\"$PIN_IMAGE\"},{\"name\":\"bootstrap-migrate\",\"image\":\"$PIN_IMAGE\"}]"
check "guard m1(e): two bootstrap-migrate containers → exit 1, never pulled, nothing changed" '
  [ "$code" -ne 0 ] && '"$nothing_changed"' && ! grep -q "docker pull" "$log" && grep -q "not in $REG" <<<"$out"'

# (f) registry part: a look-alike host that only STARTS with the registry name
run_deploy "$stubs" staging "$SHA" STUB_PIN_IMAGE="$REG.evil.example/dxhr-staging/bootstrap-migrate@sha256:$(printf 'c%.0s' {1..64})"
check "guard m1(f): pinned image on a look-alike registry host → exit 1, never pulled, nothing changed" '
  [ "$code" -ne 0 ] && '"$nothing_changed"' && ! grep -q "docker pull" "$log" && grep -q "not in $REG" <<<"$out"'

# (g) reference format: right registry, malformed reference (space in the tag)
run_deploy "$stubs" staging "$SHA" STUB_PIN_IMAGE="$REG/dxhr-staging/api:bad tag"
check "guard m1(g): malformed pinned image reference → exit 1, never pulled, nothing changed" '
  [ "$code" -ne 0 ] && '"$nothing_changed"' && ! grep -q "docker pull" "$log" && grep -q "reference is malformed" <<<"$out"'

# 4. /health answers another version (old task still serving / wrong image)
run_deploy "$stubs" staging "$SHA" STUB_HEALTH_VERSION=0.1.0
check "/health version mismatch → exit 1" '[ "$code" -ne 0 ] && grep -q "expected .$SHA." <<<"$out"'

# 5. task definition user differs from the image user → refuse before registering
run_deploy "$stubs" staging "$SHA" STUB_TD_USER=10001
check "task-definition user 10001 → exit 1 before register" '
  [ "$code" -ne 0 ] && ! grep -q "register-task-definition" "$log" && grep -q "65532:65532" <<<"$out"'

# 6. dry run: no aws / docker / curl call at all, plan printed
run_deploy "$stubs/deny" staging "$SHA" DRY_RUN=1
check "DRY_RUN=1 runs without AWS and prints the plan" '
  [ "$code" -eq 0 ] && ! grep -q "DRY_RUN called" <<<"$out" &&
  grep -q "DRY_RUN: aws stepfunctions start-execution" <<<"$out" && grep -q "until .version == $SHA" <<<"$out" &&
  grep -q "DRY_RUN: migration guard" <<<"$out" &&
  grep -qx "DRY_RUN: docker push --quiet $REG/dxhr-staging/bootstrap-migrate:$SHA" <<<"$out" &&
  ! grep -q "DRY_RUN: register dxhr-staging-bootstrap-migrate" <<<"$out"'

# 7. input validation
run_deploy "$stubs/deny" production "$SHA" DRY_RUN=1
check "production without CONFIRM_PRODUCTION → exit 2" '[ "$code" -eq 2 ]'

run_deploy "$stubs/deny" staging 'bad tag;rm' DRY_RUN=1
check "invalid tag → exit 2" '[ "$code" -eq 2 ]'

run_deploy "$stubs/deny" staging "$SHA" DRY_RUN=1 BOOTSTRAP_STATE_MACHINE_ARN=arn:aws:states:me-central-1:0:stateMachine:other
check "state machine that is not *-bootstrap-migrate → exit 2" '[ "$code" -eq 2 ]'

run_deploy "$stubs/deny" staging "$SHA" DRY_RUN=1 API_BASE_URL=http://api.example.test
check "plain-http API_BASE_URL → exit 2" '[ "$code" -eq 2 ]'

run_deploy "$stubs/deny" staging "$SHA"$'\n'"evil" DRY_RUN=1
check "tag with an embedded newline → exit 2 (whole-string match)" '[ "$code" -eq 2 ]'

run_deploy "$stubs/deny" staging "$(printf 'a%.0s' {1..65})" DRY_RUN=1
check "tag longer than 64 (api APP_VERSION limit) → exit 2" '[ "$code" -eq 2 ]'

# ---------- build-images.sh (stub docker: records each build argv element on its own line) ----------
build="$here/build-images.sh"
bstubs="$(mktemp -d)"
cat > "$bstubs/docker" <<'STUB'
#!/usr/bin/env bash
if [ "$1" = "buildx" ]; then echo "BUILD" >> "$STUB_LOG"; for a in "$@"; do printf 'arg:%s\n' "$a" >> "$STUB_LOG"; done; exit 0; fi
if [ "$1 $2" = "image inspect" ]; then
  case "$*" in
    *Architecture*) echo amd64 ;; *Os*) echo linux ;; *Config.User*) echo "${STUB_IMG_USER:-65532:65532}" ;;
    *Config.Env*) echo "PATH=/usr/bin" ;;
    *dxhr/bootstrap-migrate:*Config.Labels*) echo "${STUB_BOOT_MIG-${STUB_IMG_MIG-}}" ;; # T-0072 planted mismatch
    *Config.Labels*) echo "${STUB_IMG_MIG-}" ;;
  esac; exit 0
fi
exit 0
STUB
chmod +x "$bstubs/docker"

# ---------- migrations-hash.sh (T-0069) ----------
hasher="$here/migrations-hash.sh"
mfix="$(mktemp -d)"
mkdir -p "$mfix/m"; printf 'create table a();\n' > "$mfix/m/0001_a.sql"; printf 'create table b();\n' > "$mfix/m/0002_b.sql"
printf '# notes\n' > "$mfix/m/README.md"
# T-0073 m2: the bootstrap SQL (roles.sql …) is part of the set; fixture bootstrap dir $mfix/b.
mkdir -p "$mfix/b"; printf 'create role app_user;\n' > "$mfix/b/roles.sql"; printf 'select 1;\n' > "$mfix/b/maintenance_check.sql"
MIG_FIX=$(bash "$hasher" "$mfix/m" "$mfix/b")
# hash_of <migrations dir> [bootstrap dir, default $mfix/b] → sets $out, $code (no log/sdir: reuse check with a dummy sdir)
hash_of() { sdir="$(mktemp -d)"; log="$sdir/calls.log"; : > "$log"; out=$(bash "$hasher" "$1" "${2:-$mfix/b}" 2>&1); code=$?; }

hash_of "$mfix/m"
check "hash: 64 hex, same files → same hash (deterministic)" '[ "$code" -eq 0 ] && [[ $out =~ ^[0-9a-f]{64}$ ]] && [ "$out" = "$MIG_FIX" ]'

cp -R "$mfix/m" "$mfix/doc"; printf '# changed\n' >> "$mfix/doc/README.md"; printf 'x\n' > "$mfix/doc/AREA.md"
hash_of "$mfix/doc"
check "hash: non-.sql files (README/AREA) do not count" '[ "$code" -eq 0 ] && [ "$out" = "$MIG_FIX" ]'

cp -R "$mfix/m" "$mfix/add"; printf 'create table c();\n' > "$mfix/add/0003_c.sql"
hash_of "$mfix/add"
check "hash: a new migration file → another hash" '[ "$code" -eq 0 ] && [ "$out" != "$MIG_FIX" ]'

cp -R "$mfix/m" "$mfix/edit"; printf 'create table b(x int);\n' > "$mfix/edit/0002_b.sql"
hash_of "$mfix/edit"
check "hash: an edited migration → another hash" '[ "$code" -eq 0 ] && [ "$out" != "$MIG_FIX" ]'

cp -R "$mfix/m" "$mfix/ren"; mv "$mfix/ren/0002_b.sql" "$mfix/ren/0003_b.sql"
hash_of "$mfix/ren"
check "hash: a renamed migration (same bytes) → another hash" '[ "$code" -eq 0 ] && [ "$out" != "$MIG_FIX" ]'

mkdir -p "$mfix/empty"; printf 'x\n' > "$mfix/empty/README.md"
hash_of "$mfix/empty"
check "hash: no .sql file → exit 2 (an empty set never matches)" '[ "$code" -eq 2 ]'

hash_of "$mfix/missing"
check "hash: missing directory → exit 2" '[ "$code" -eq 2 ]'

# T-0073 (claude-db #107): sqlx discovers migrations NON-recursively → a .sql in a sub-directory is not a migration.
cp -R "$mfix/m" "$mfix/sub"; mkdir -p "$mfix/sub/archive"; printf 'drop table a;\n' > "$mfix/sub/archive/0003_x.sql"
hash_of "$mfix/sub"
check "hash: a .sql in a sub-directory of migrations does not count (sqlx reads the folder non-recursively)" '
  [ "$code" -eq 0 ] && [ "$out" = "$MIG_FIX" ]'

# T-0073 m2: bootstrap SQL is in the set
cp -R "$mfix/b" "$mfix/b-edit"; printf 'create role app_user; grant x;\n' > "$mfix/b-edit/roles.sql"
hash_of "$mfix/m" "$mfix/b-edit"
check "hash: an edited bootstrap roles.sql → another hash (claude-qa #107 m2)" '[ "$code" -eq 0 ] && [ "$out" != "$MIG_FIX" ]'

cp -R "$mfix/b" "$mfix/b-add"; printf 'select 2;\n' > "$mfix/b-add/app_database.sql"
hash_of "$mfix/m" "$mfix/b-add"
check "hash: a new bootstrap .sql file → another hash" '[ "$code" -eq 0 ] && [ "$out" != "$MIG_FIX" ]'

# a file moved from migrations to bootstrap (same name, same bytes) must change the hash
mkdir -p "$mfix/mv-m" "$mfix/mv-b"; cp "$mfix/m/0001_a.sql" "$mfix/mv-m/"; cp "$mfix/m/0002_b.sql" "$mfix/b/"* "$mfix/mv-b/"
hash_of "$mfix/mv-m" "$mfix/mv-b"
check "hash: a file moved between the migrations and bootstrap sets → another hash" '[ "$code" -eq 0 ] && [ "$out" != "$MIG_FIX" ]'

cp -R "$mfix/b" "$mfix/b-doc"; printf '# x\n' > "$mfix/b-doc/README.md"
hash_of "$mfix/m" "$mfix/b-doc"
check "hash: non-.sql files in the bootstrap dir do not count" '[ "$code" -eq 0 ] && [ "$out" = "$MIG_FIX" ]'

hash_of "$mfix/m" "$mfix/missing-b"
check "hash: missing bootstrap directory → exit 2" '[ "$code" -eq 2 ]'

hash_of "$mfix/m" "$mfix/empty"
check "hash: bootstrap directory without .sql → exit 2" '[ "$code" -eq 2 ]'

# T-0086 F3: sqlx (migrate! / include_str!) follows symlinks, `find -type f` does not → a symlink directly in
# either set must fail closed (exit 2), not be silently left out of the hash. Needs real symlinks: Git Bash on
# Windows without symlink rights copies instead, so the check is skipped there only (CI runs on Linux).
mkdir -p "$mfix/elsewhere"; printf 'create table z();\n' > "$mfix/elsewhere/z.sql"
cp -R "$mfix/m" "$mfix/lnk-m"; ln -s "$mfix/elsewhere/z.sql" "$mfix/lnk-m/0003_z.sql" 2>/dev/null || true
cp -R "$mfix/b" "$mfix/lnk-b"; ln -s "$mfix/elsewhere/z.sql" "$mfix/lnk-b/app_database.sql" 2>/dev/null || true
if [ -L "$mfix/lnk-m/0003_z.sql" ] && [ -L "$mfix/lnk-b/app_database.sql" ]; then
  hash_of "$mfix/lnk-m"
  check "hash: a symlinked migration → exit 2 (sqlx would embed it, the hash would skip it)" '[ "$code" -eq 2 ] && grep -q symlink <<<"$out"'
  hash_of "$mfix/m" "$mfix/lnk-b"
  check "hash: a symlinked bootstrap .sql → exit 2" '[ "$code" -eq 2 ] && grep -q symlink <<<"$out"'
else
  case "$(uname -s)" in
    MINGW*|MSYS*|CYGWIN*) echo "skip hash symlink cases: this shell cannot create symlinks" ;;
    *) check "hash: symlink fixtures could be created" 'false' ;;
  esac
fi

# run_build <tag> [VAR=value ...] → sets $out, $code, $log, $sdir
run_build() {
  local tg="$1"; shift
  sdir="$(mktemp -d)"; log="$sdir/calls.log"; : > "$log"
  out=$(env PATH="$bstubs:$PATH" STUB_LOG="$log" MIGRATIONS_DIR="$mfix/m" BOOTSTRAP_SQL_DIR="$mfix/b" STUB_IMG_MIG="$MIG_FIX" "$@" bash "$build" "$tg" 2>&1)
  code=$?
}

run_build "$SHA"
check "build passes --build-arg APP_VERSION=<tag> to every service build (api /health version, T-0064)" '
  [ "$code" -eq 0 ] && [ "$(grep -c "^BUILD$" "$log")" -eq 3 ] &&
  [ "$(grep -cx "arg:APP_VERSION=$SHA" "$log")" -eq 3 ] &&
  [ "$(grep -cx "arg:--build-arg" "$log")" -eq 3 ] &&
  [ "$(grep -cx "arg:--platform" "$log")" -eq 3 ] && [ "$(grep -cx "arg:linux/amd64" "$log")" -eq 3 ]'

run_build "$SHA"
check "build labels every image org.datropix.migrations.sha256=<migrations-hash> (T-0069)" '
  [ "$code" -eq 0 ] && [ "$(grep -cx "arg:org.datropix.migrations.sha256=$MIG_FIX" "$log")" -eq 3 ]'

run_build "$SHA"
check "build: default = api, worker AND bootstrap-migrate targets; all three carry the same label (T-0072)" '
  [ "$code" -eq 0 ] && all=1 && for t in api worker bootstrap-migrate; do grep -qx "arg:dxhr/$t:$SHA" "$log" &&
  grep -A1 -x "arg:--target" "$log" | grep -qx "arg:$t" || all=0; done && [ "$all" -eq 1 ] &&
  grep -q "all images (api worker bootstrap-migrate) carry org.datropix.migrations.sha256=$MIG_FIX" <<<"$out"'

run_build "$SHA" STUB_BOOT_MIG="$MIG_B"
check "build: planted label mismatch on the bootstrap-migrate image only → exit 1 (T-0072)" '
  [ "$code" -ne 0 ] && grep -q "dxhr/bootstrap-migrate:$SHA label org.datropix.migrations.sha256" <<<"$out" &&
  grep -q "2 different org.datropix.migrations.sha256 values" <<<"$out"'

run_build "$SHA" STUB_IMG_MIG="<no value>"
check "build: image without the migrations label → exit 1" '[ "$code" -ne 0 ] && grep -q "org.datropix.migrations.sha256" <<<"$out"'

run_build "$SHA" MIGRATIONS_DIR="$mfix/empty"
check "build: no migration set → exit 1, nothing built" '[ "$code" -ne 0 ] && ! grep -q BUILD "$log"'

run_build "$SHA" STUB_IMG_USER=root
check "build: image USER root → exit 1" '[ "$code" -ne 0 ] && grep -q "USER is" <<<"$out"'

run_build "$SHA"$'\n'"evil"
check "build: tag with an embedded newline → exit 2, nothing built" '[ "$code" -eq 2 ] && ! grep -q BUILD "$log"'

# ---------- load-images.sh (deploy job side: artifact must be exactly what the build job built) ----------
loader="$here/load-images.sh"
cat > "$bstubs/docker" <<'STUB'
#!/usr/bin/env bash
if [ "$1" = "load" ]; then cat >/dev/null; echo "LOAD" >> "$STUB_LOG"; exit 0; fi
if [ "$1 $2" = "image inspect" ]; then
  case "$*" in
    *.Id*) echo "${STUB_IMG_ID}" ;; *Architecture*) echo amd64 ;; *Config.User*) echo 65532:65532 ;;
  esac; exit 0
fi
exit 0
STUB
chmod +x "$bstubs/docker"
ID_A="sha256:$(printf 'a%.0s' {1..64})"; ID_B="sha256:$(printf 'b%.0s' {1..64})"
# run_load <ids> [VAR=value ...] → sets $out, $code, $log, $sdir
run_load() {
  local idl="$1"; shift
  sdir="$(mktemp -d)"; log="$sdir/calls.log"; : > "$log"; mkdir -p "$sdir/rel/images"
  for s in api worker bootstrap-migrate; do echo x | gzip > "$sdir/rel/images/$s.tar.gz"; done
  out=$(env PATH="$bstubs:$PATH" STUB_LOG="$log" STUB_IMG_ID="$ID_A" "$@" bash "$loader" "$sdir/rel" "$SHA" "$idl" 2>&1)
  code=$?
}

run_load "api=$ID_A worker=$ID_A bootstrap-migrate=$ID_A"
check "load: recorded ids match → exit 0, api + worker + bootstrap-migrate loaded" '[ "$code" -eq 0 ] && [ "$(grep -c LOAD "$log")" -eq 3 ]'

run_load "api=$ID_A worker=$ID_A"
check "load: bootstrap-migrate missing from the build job list → exit 1 (T-0075)" '
  [ "$code" -ne 0 ] && grep -q "release image bootstrap-migrate is not in the build job" <<<"$out"'

run_load "api=$ID_A worker=$ID_A bootstrap-migrate=$ID_A api=$ID_A"
check "load: an image listed twice → exit 2" '[ "$code" -eq 2 ]'

run_load "api=$ID_B worker=$ID_A bootstrap-migrate=$ID_A"
check "load: artifact image id differs from the build job id → exit 1" '[ "$code" -ne 0 ] && grep -q "differs" <<<"$out"'

run_load "api=not-an-id"
check "load: malformed id entry → exit 2" '[ "$code" -eq 2 ]'
rm -rf "$bstubs" "$mfix"

echo "deploy tests: $pass passed, $failn failed"
[ "$failn" -eq 0 ]
