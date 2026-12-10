#!/usr/bin/env bash
# Offline tests for the production EventBridge alert patterns (T-0067), the offline equivalent of
# `aws events test-event-pattern` (no AWS account, no credentials, no network).
#
# The patterns live as JSON templates in infra/envs/production/event-patterns/*.json.tftpl; break_glass.tf
# renders them with templatefile(). Here the SAME files are rendered with the values the production tftest
# sees (dxhr-production) and matched by a small jq implementation of the EventBridge operators the templates
# use (exact values, anything-but, wildcard, prefix, suffix, exists, $or, nested objects, array event values).
# Any other operator is an error, never a silent pass.
#
# Every template needs at least one event that MUST alert and one that must NOT. Mutants (a pattern
# weakened on purpose) must make at least one case fail, so the cases really constrain the patterns.
# Usage: bash infra/scripts/test-event-patterns.sh   (needs bash + jq)
set -uo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
infra="$(cd "$here/.." && pwd)"
tpl_dir="$infra/envs/production/event-patterns"
bg="$infra/envs/production/break_glass.tf"
command -v jq >/dev/null 2>&1 || { echo "FAIL event patterns: jq is required (not skipped)"; exit 1; }
[ -d "$tpl_dir" ] || { echo "FAIL event patterns: $tpl_dir missing"; exit 1; }

N=dxhr-production
ACCT=000000000000
MUTATE=""   # sed expression applied to the rendered pattern (mutant runs only)

render() { # render <rule>: the template with the production test values (same as tests/production.tftest.hcl)
  sed -e "s|\${break_glass_role_name}|$N-break-glass|g" \
      -e "s|\${break_glass_role_arn}|arn:aws:iam::$ACCT:role/$N-break-glass|g" \
      -e "s|\${expected_secret_readers_json}|[\"$N-api-ecs-exec\",\"$N-browser-runner-ecs-exec\",\"$N-worker-ecs-exec\",\"$N-bootstrap-exec\"]|g" \
      -e "s|\${bootstrap_family}|$N-bootstrap-migrate|g" \
      -e "s|\${bootstrap_sfn_role}|$N-bootstrap-sfn|g" \
      -e "s|\${bootstrap_exec_role}|$N-bootstrap-exec|g" \
      -e "s|\${migrator_url_secret_name}|$N/app/migrator-database-url|g" \
      -e "s|\${role_passwords_secret_name}|$N/db/role-passwords|g" \
      "$tpl_dir/$1.json.tftpl" | sed -e "${MUTATE:-s/^//}"
}

MATCH=$(cat <<'JQ'
def esc: gsub("(?<c>[.+?^${}()|\\[\\]\\\\])"; "\\\(.c)");
def wild($p): test("^" + ($p | split("*") | map(esc) | join(".*")) + "$");
def leaf($m; $v):
  if ($m|type) == "object" then
    if ($m|keys) == ["exists"] then (($v != null) == $m.exists)
    elif $v == null then false
    elif ($m|keys) == ["anything-but"] then
      ($m["anything-but"]) as $ab
      | if ($ab|type) == "array" then ([$ab[] | . == $v] | any | not)
        elif ($ab|type) == "object" then error("unsupported anything-but form")
        else $ab != $v end
    elif ($m|keys) == ["wildcard"] then (($v|type) == "string" and ($v | wild($m.wildcard)))
    elif ($m|keys) == ["prefix"] then (($v|type) == "string" and ($v | startswith($m.prefix)))
    elif ($m|keys) == ["suffix"] then (($v|type) == "string" and ($v | endswith($m.suffix)))
    else error("unsupported operator \($m|keys)") end
  else $v == $m end;
def vmatch($arr; $v):
  if ($v|type) == "array" then any($v[] as $x | $arr[] | leaf(.; $x); .)
  else any($arr[] | leaf(.; $v); .) end;
def pmatch($p; $e):
  all($p | to_entries[] | .key as $k | .value as $val
      | if $k == "$or" then any($val[] | pmatch(.; $e); .)
        elif ($val|type) == "array" then vmatch($val; (if ($e|type) == "object" then $e[$k] else null end))
        elif ($val|type) == "object" then (($e|type) == "object") and (($e[$k]|type) == "object") and pmatch($val; $e[$k])
        else error("pattern leaf must be an array or an object") end; .);
pmatch($p; $e)
JQ
)

# CloudTrail-shaped sample events (synthetic names only).
ev() { # ev <source> <eventName> <userIdentity json> <requestParameters json>
  jq -nc --arg s "$1" --arg n "$2" --argjson u "$3" --argjson r "$4" \
    '{source: $s, "detail-type": "AWS API Call via CloudTrail", detail: {eventName: $n, userIdentity: $u, requestParameters: $r}}'
}
role() { printf '{"type":"AssumedRole","sessionContext":{"sessionIssuer":{"type":"Role","userName":"%s"}}}' "$1"; }
ROOT='{"type":"Root"}'
IAMU='{"type":"IAMUser","userName":"synthetic-user"}'
TD="arn:aws:ecs:me-central-1:$ACCT:task-definition"
SM="arn:aws:states:me-central-1:$ACCT:stateMachine"
SEC="arn:aws:secretsmanager:me-central-1:$ACCT:secret"

pass=0; failn=0; casefail=0
declare -A seen_pos seen_neg
check() { # check <rule> <1=must alert|0=must not> <name> <event json>
  local rule="$1" want="$2" name="$3" event="$4" got
  if [ "$want" = 1 ]; then seen_pos[$rule]=1; else seen_neg[$rule]=1; fi
  got=$(jq -n --argjson p "$(render "$rule")" --argjson e "$event" "$MATCH" 2>&1)
  case "$got" in true) got=1 ;; false) got=0 ;; esac
  if [ "$got" = "$want" ]; then
    [ -n "$MUTATE" ] || { pass=$((pass+1)); echo "ok   $rule: $name"; }
  else
    casefail=$((casefail+1)); [ -n "$MUTATE" ] || { failn=$((failn+1)); echo "FAIL $rule: $name (want $want, got $got)"; }
  fi
}

cases() {
  # break-glass role: every API call alerts
  check break_glass_used 1 "break-glass role calls ecs:RunTask" "$(ev aws.ecs RunTask "$(role $N-break-glass)" '{}')"
  check break_glass_used 0 "api execution role reads its secret" "$(ev aws.secretsmanager GetSecretValue "$(role $N-api-ecs-exec)" '{}')"

  check break_glass_assumed 1 "AssumeRole of the break-glass role" "$(ev aws.sts AssumeRole "$IAMU" "{\"roleArn\":\"arn:aws:iam::$ACCT:role/$N-break-glass\"}")"
  check break_glass_assumed 0 "AssumeRole of the deploy role" "$(ev aws.sts AssumeRole "$IAMU" "{\"roleArn\":\"arn:aws:iam::$ACCT:role/$N-github-deploy\"}")"

  # secret reads: silent for the per-service execution roles + bootstrap-exec, loud for any other role
  check secret_read_by_human 1 "GetSecretValue by a human admin role" "$(ev aws.secretsmanager GetSecretValue "$(role $N-admin)" "{\"secretId\":\"$N/db/master\"}")"
  check secret_read_by_human 1 "GetSecretValue by the deploy role" "$(ev aws.secretsmanager GetSecretValue "$(role $N-github-deploy)" "{\"secretId\":\"$N/app/database-url\"}")"
  check secret_read_by_human 0 "api execution role (normal task start)" "$(ev aws.secretsmanager GetSecretValue "$(role $N-api-ecs-exec)" "{\"secretId\":\"$N/app/database-url\"}")"
  check secret_read_by_human 0 "bootstrap execution role (normal deploy)" "$(ev aws.secretsmanager GetSecretValue "$(role $N-bootstrap-exec)" "{\"secretId\":\"$N/db/master\"}")"
  check secret_read_by_human 0 "other API (ListSecrets) by a human role" "$(ev aws.secretsmanager ListSecrets "$(role $N-admin)" '{}')"

  check secret_read_by_root_or_user 1 "GetSecretValue by root" "$(ev aws.secretsmanager GetSecretValue "$ROOT" '{}')"
  check secret_read_by_root_or_user 1 "GetSecretValue by an IAM user" "$(ev aws.secretsmanager GetSecretValue "$IAMU" '{}')"
  check secret_read_by_root_or_user 0 "GetSecretValue by an assumed role" "$(ev aws.secretsmanager GetSecretValue "$(role $N-api-ecs-exec)" '{}')"

  # bootstrap task: only its state machine may start it
  check bootstrap_run_outside_state_machine 1 "deploy role RunTask of a bootstrap revision" "$(ev aws.ecs RunTask "$(role $N-github-deploy)" "{\"taskDefinition\":\"$TD/$N-bootstrap-migrate:7\"}")"
  check bootstrap_run_outside_state_machine 1 "human role RunTask by family name" "$(ev aws.ecs RunTask "$(role $N-admin)" "{\"taskDefinition\":\"$N-bootstrap-migrate\"}")"
  check bootstrap_run_outside_state_machine 1 "StartTask by root" "$(ev aws.ecs StartTask "$ROOT" "{\"taskDefinition\":\"$TD/$N-bootstrap-migrate:7\"}")"
  check bootstrap_run_outside_state_machine 0 "the state machine role runs it (normal deploy)" "$(ev aws.ecs RunTask "$(role $N-bootstrap-sfn)" "{\"taskDefinition\":\"$TD/$N-bootstrap-migrate:7\"}")"
  check bootstrap_run_outside_state_machine 0 "deploy role RunTask of another family" "$(ev aws.ecs RunTask "$(role $N-github-deploy)" "{\"taskDefinition\":\"$TD/$N-api:3\"}")"

  # what runs with the master secret changed
  check bootstrap_definition_changed 1 "new revision of the bootstrap family" "$(ev aws.ecs RegisterTaskDefinition "$(role $N-github-deploy)" "{\"family\":\"$N-bootstrap-migrate\"}")"
  check bootstrap_definition_changed 1 "other family passing the bootstrap execution role" "$(ev aws.ecs RegisterTaskDefinition "$(role $N-github-deploy)" "{\"family\":\"$N-x\",\"executionRoleArn\":\"arn:aws:iam::$ACCT:role/$N-bootstrap-exec\"}")"
  check bootstrap_definition_changed 1 "state machine updated" "$(ev aws.states UpdateStateMachine "$(role $N-admin)" "{\"stateMachineArn\":\"$SM:$N-bootstrap-migrate\"}")"
  check bootstrap_definition_changed 1 "state machine deleted" "$(ev aws.states DeleteStateMachine "$(role $N-admin)" "{\"stateMachineArn\":\"$SM:$N-bootstrap-migrate\"}")"
  check bootstrap_definition_changed 0 "api revision with its own execution role (normal deploy)" "$(ev aws.ecs RegisterTaskDefinition "$(role $N-github-deploy)" "{\"family\":\"$N-api\",\"executionRoleArn\":\"arn:aws:iam::$ACCT:role/$N-api-ecs-exec\"}")"
  check bootstrap_definition_changed 0 "StartExecution of the state machine (normal deploy)" "$(ev aws.states StartExecution "$(role $N-github-deploy)" "{\"stateMachineArn\":\"$SM:$N-bootstrap-migrate\"}")"
  check bootstrap_definition_changed 0 "another state machine updated" "$(ev aws.states UpdateStateMachine "$(role $N-admin)" "{\"stateMachineArn\":\"$SM:$N-other\"}")"

  # migrator URL: only bootstrap-exec may read it
  check migrator_url_read 1 "api execution role reads the migrator URL by name" "$(ev aws.secretsmanager GetSecretValue "$(role $N-api-ecs-exec)" "{\"secretId\":\"$N/app/migrator-database-url\"}")"
  check migrator_url_read 1 "deploy role reads it by full ARN" "$(ev aws.secretsmanager GetSecretValue "$(role $N-github-deploy)" "{\"secretId\":\"$SEC:$N/app/migrator-database-url-AbC123\"}")"
  check migrator_url_read 1 "root reads it" "$(ev aws.secretsmanager GetSecretValue "$ROOT" "{\"secretId\":\"$N/app/migrator-database-url\"}")"
  check migrator_url_read 0 "bootstrap execution role reads it (normal deploy)" "$(ev aws.secretsmanager GetSecretValue "$(role $N-bootstrap-exec)" "{\"secretId\":\"$N/app/migrator-database-url\"}")"
  check migrator_url_read 0 "api execution role reads its own URL" "$(ev aws.secretsmanager GetSecretValue "$(role $N-api-ecs-exec)" "{\"secretId\":\"$N/app/database-url\"}")"
  # T-0071 (security #91 N1): the role-passwords secret is watched by the same rule
  check migrator_url_read 1 "worker execution role reads the role passwords by name" "$(ev aws.secretsmanager GetSecretValue "$(role $N-worker-ecs-exec)" "{\"secretId\":\"$N/db/role-passwords\"}")"
  check migrator_url_read 1 "human role reads the role passwords by full ARN" "$(ev aws.secretsmanager GetSecretValue "$(role $N-admin)" "{\"secretId\":\"$SEC:$N/db/role-passwords-XyZ789\"}")"
  check migrator_url_read 1 "IAM user reads the role passwords" "$(ev aws.secretsmanager GetSecretValue "$IAMU" "{\"secretId\":\"$N/db/role-passwords\"}")"
  check migrator_url_read 0 "bootstrap execution role reads the role passwords (normal deploy)" "$(ev aws.secretsmanager GetSecretValue "$(role $N-bootstrap-exec)" "{\"secretId\":\"$N/db/role-passwords\"}")"
  # T-0086 F2: batch reads. AWS documents a per-secret GetSecretValue entry for each secret a BatchGetSecretValue
  # call returns; the batch event itself is matched too (its requestParameters carry a list or filters, not a
  # secretId), so a batch read alerts even if the per-secret entry lacks the secretId. Nothing of ours batch-reads.
  check migrator_url_read 1 "deploy role batch-reads the migrator URL by list" "$(ev aws.secretsmanager BatchGetSecretValue "$(role $N-github-deploy)" "{\"secretIdList\":[\"$N/app/migrator-database-url\"]}")"
  check migrator_url_read 1 "human role batch-reads by name filter" "$(ev aws.secretsmanager BatchGetSecretValue "$(role $N-admin)" "{\"filters\":[{\"key\":\"name\",\"values\":[\"$N/db\"]}]}")"
  check migrator_url_read 1 "bootstrap execution role batch-reads (never on a normal deploy)" "$(ev aws.secretsmanager BatchGetSecretValue "$(role $N-bootstrap-exec)" "{\"secretIdList\":[\"$N/db/role-passwords\"]}")"
  check migrator_url_read 0 "other read-only call (DescribeSecret) on the migrator URL" "$(ev aws.secretsmanager DescribeSecret "$(role $N-admin)" "{\"secretId\":\"$N/app/migrator-database-url\"}")"
  check secret_read_by_human 1 "BatchGetSecretValue by a human admin role" "$(ev aws.secretsmanager BatchGetSecretValue "$(role $N-admin)" "{\"secretIdList\":[\"$N/db/master\"]}")"
  check secret_read_by_human 0 "BatchGetSecretValue by an execution role (not a human)" "$(ev aws.secretsmanager BatchGetSecretValue "$(role $N-api-ecs-exec)" "{\"secretIdList\":[\"$N/app/database-url\"]}")"
  check secret_read_by_root_or_user 1 "BatchGetSecretValue by root" "$(ev aws.secretsmanager BatchGetSecretValue "$ROOT" "{\"filters\":[{\"key\":\"all\",\"values\":[\"x\"]}]}")"
  check secret_read_by_root_or_user 1 "BatchGetSecretValue by an IAM user" "$(ev aws.secretsmanager BatchGetSecretValue "$IAMU" "{\"secretIdList\":[\"$N/db/master\"]}")"
}

# 1. Every rule in break_glass.tf is a template here, and every template is used.
rules=$(grep -oE 'event-patterns/[a-z_]+\.json\.tftpl' "$bg" | sed -E 's|event-patterns/||; s|\.json\.tftpl||' | sort -u)
nrules=$(grep -cE '^resource "aws_cloudwatch_event_rule"' "$bg")
nuses=$(grep -cE 'event_pattern[[:space:]]*=[[:space:]]*templatefile\("\$\{path\.module\}/event-patterns/' "$bg")
if [ "$nrules" -ne "$nuses" ]; then failn=$((failn+1)); echo "FAIL break_glass.tf has $nrules event rules but $nuses use an event-patterns/ template"; fi
for t in "$tpl_dir"/*.json.tftpl; do
  r="$(basename "$t" .json.tftpl)"
  grep -qx "$r" <<<"$rules" || { failn=$((failn+1)); echo "FAIL template $r is not used by break_glass.tf"; }
  out=$(render "$r")
  if grep -q '\${' <<<"$out"; then failn=$((failn+1)); echo "FAIL template $r has a placeholder this test does not render"; fi
  jq -e . >/dev/null 2>&1 <<<"$out" || { failn=$((failn+1)); echo "FAIL template $r does not render to valid JSON"; }
done

# 1b. T-0077 item 3 (claude-qa N6): render() above uses hand-typed values. Each placeholder must be pinned by
#     its own tftest assert (error_message "placeholder <name>: …"), which checks the value Terraform renders.
tft="$infra/envs/production/tests/production.tftest.hcl"
for p in $(grep -ohE '\$\{[a-z_]+\}' "$tpl_dir"/*.json.tftpl | sort -u | sed -E 's/^\$\{//; s/\}$//'); do
  if grep -qE "error_message[[:space:]]*=[[:space:]]*\"placeholder $p:" "$tft"; then pass=$((pass+1)); echo "ok   placeholder $p is pinned by a tftest assert"
  else failn=$((failn+1)); echo "FAIL placeholder $p has no tftest assert (error_message \"placeholder $p: …\") in $tft"; fi
done

# 2. The cases.
cases
for r in $rules; do
  [ -n "${seen_pos[$r]:-}" ] || { failn=$((failn+1)); echo "FAIL $r has no 'must alert' case"; }
  [ -n "${seen_neg[$r]:-}" ] || { failn=$((failn+1)); echo "FAIL $r has no 'must not alert' case"; }
done

# 3. Mutants: each weakens or widens one pattern; the cases must catch it.
mutant() { # mutant <name> <sed expression>
  MUTATE="$2"; casefail=0; cases >/dev/null; MUTATE=""
  if [ "$casefail" -gt 0 ]; then pass=$((pass+1)); echo "ok   mutant caught: $1"
  else failn=$((failn+1)); echo "FAIL mutant NOT caught: $1"; fi
}
mutant "secret readers list also excludes the deploy role" "s|\"$N-bootstrap-exec\"\]|\"$N-bootstrap-exec\",\"$N-github-deploy\"]|"
mutant "bootstrap run rule excludes the deploy role instead of the state machine role" "s|\"anything-but\": \"$N-bootstrap-sfn\"|\"anything-but\": \"$N-github-deploy\"|"
mutant "bootstrap definition rule loses UpdateStateMachine" 's|"UpdateStateMachine", ||'
mutant "migrator rule matches the exact name only (ARN form missed)" "s|\"wildcard\": \"\*$N/app/migrator-database-url\*\"|\"wildcard\": \"$N/app/migrator-database-url\"|"
mutant "role-passwords secret dropped from the migrator rule (T-0071)" "s|, { \"wildcard\": \"\*$N/db/role-passwords\*\" }||"
mutant "role-passwords matched by exact name only (ARN form missed, T-0071)" "s|\"wildcard\": \"\*$N/db/role-passwords\*\"|\"wildcard\": \"$N/db/role-passwords\"|"
mutant "root/IAM-user branch dropped from the migrator rule" 's|"type": \["Root", "IAMUser"\]|"type": ["Nobody"]|'
mutant "break-glass assumed rule watches another source" 's|"aws.sts"|"aws.iam"|'
mutant "batch-read branch dropped from the migrator rule (T-0086)" 's|"eventName": \["BatchGetSecretValue"\]|"eventName": ["NoSuchCall"]|'
mutant "batch reads dropped from the human / root rules (T-0086)" 's|"GetSecretValue", "BatchGetSecretValue"|"GetSecretValue"|'

echo "event pattern tests: $pass passed, $failn failed"
[ "$failn" -eq 0 ]
