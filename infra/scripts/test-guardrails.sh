#!/usr/bin/env bash
# Tests for check-guardrails.sh: the real infra/ must pass, and each seeded violation must fail.
# Usage: infra/scripts/test-guardrails.sh   (run from the repo root)
set -uo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
check="$here/check-guardrails.sh"
infra="$(cd "$here/.." && pwd)"
pass=0; failn=0

expect() { # expect <0|1> <name> <dir>
  local want="$1" name="$2" dir="$3" got
  out=$(bash "$check" "$dir" 2>&1); got=$?
  [ "$got" -ne 0 ] && got=1
  if [ "$got" = "$want" ]; then pass=$((pass+1)); echo "ok   $name";
  else failn=$((failn+1)); echo "FAIL $name (want exit $want, got $got)"; echo "$out" | sed 's/^/     /'; fi
}

fresh() { # copy infra (without provider binaries / Terraform data dirs) into a temp dir, print its path
  local d; d="$(mktemp -d)"
  (cd "$infra" && find . -type f \( -name '*.tf' -o -name '*.sh' -o -name '*.md' -o -name '*.example' \
      -o -name '*.hcl' -o -name '*.sql' -o -name '*.yml' -o -name '*.json' \) \
      -not -path '*/.terraform/*' | tar -cf - -T -) | (cd "$d" && tar -xf -)
  echo "$d"
}

expect 0 "real infra passes" "$infra"

d=$(fresh); sed -i 's/synthetic_data_only = true/synthetic_data_only = false/' "$d/envs/staging/main.tf"
expect 1 "G1 staging not synthetic" "$d"; rm -rf "$d"

d=$(fresh); printf '\nlocals { x = "dxhr-staging/connectors/jisr-api-key" }\n' >> "$d/envs/staging/main.tf"
expect 1 "G2 connector secret in staging" "$d"; rm -rf "$d"

d=$(fresh); printf '\n# seed from db/seeds/pilot-export.sql\n' >> "$d/envs/staging/main.tf"
expect 1 "G3 non-synthetic seed" "$d"; rm -rf "$d"

d=$(fresh); printf '\nlocals { k = "AKIA%s" }\n' "ABCDEFGHIJKLMNOP" >> "$d/envs/staging/main.tf"
expect 1 "G4 AWS key in file" "$d"; rm -rf "$d"

d=$(fresh); printf '\nlocals { password = "hunter2hunter2" }\n' >> "$d/envs/staging/main.tf"
expect 1 "G4 literal password" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/storage_encrypted     = true/storage_encrypted     = false/' "$d/modules/platform/database.tf"
expect 1 "G6 unencrypted RDS" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_cloudwatch_log_group" "x" {\n  name = "x"\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G6 log group without KMS" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_s3_bucket" "naked" {\n  bucket = "x"\n}\n' >> "$d/modules/platform/storage.tf"
expect 1 "G6 bucket without SSE" "$d"; rm -rf "$d"

d=$(fresh); sed -i '/kms_key_arn = var.kms_data_key_arn/d' "$d/monitoring/backup.tf"
expect 1 "G8 backup vault without KMS" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_sns_topic" "plain" {\n  name = "x"\n}\n' >> "$d/monitoring/alerts.tf"
expect 1 "G8 SNS topic without KMS" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_backup_plan" "x" {\n  rule {\n    copy_action { destination_vault_arn = "x" }\n  }\n}\n' >> "$d/monitoring/backup.tf"
mkdir -p "$d/envs/production"
expect 1 "G7 cross-region copy in monitoring" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/value = "terse"/value = "default"/' "$d/modules/platform/database.tf"
expect 1 "G10 verbose DB error log" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/value = "panic"/value = "error"/' "$d/modules/platform/database.tf"
expect 1 "G10 failing SQL logged" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/value = "ddl"/value = "all"/' "$d/modules/platform/database.tf"
expect 1 "G10 log_statement all" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "leak" {\n  statement {\n    actions   = ["kms:Decrypt"]\n    resources = [aws_kms_key.data.arn]\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G10 data key Decrypt without ViaService" "$d"; rm -rf "$d"

if [ -d "$infra/envs/production" ]; then
  d=$(fresh); printf '\nresource "aws_backup_plan" "dr" {\n  rule {\n    copy_action { destination_vault_arn = "x" }\n  }\n}\n' >> "$d/envs/production/main.tf"
  expect 1 "G7 cross-region backup copy" "$d"; rm -rf "$d"

  d=$(fresh); printf '\nvariable "fallback_region" {\n  default = "eu-west-1"\n}\n' >> "$d/envs/production/variables.tf"
  expect 1 "G7 non-KSA region in production variables" "$d"; rm -rf "$d"

  d=$(fresh); sed -i 's/db_multi_az              = true/db_multi_az              = false/' "$d/envs/production/main.tf"
  expect 1 "G9 production DB not Multi-AZ" "$d"; rm -rf "$d"

  d=$(fresh); sed -i 's/backup_vault_lock             = true/backup_vault_lock             = false/' "$d/envs/production/main.tf"
  expect 1 "G9 production vault lock off" "$d"; rm -rf "$d"

  d=$(fresh); sed -i 's/enable_execute_command = false/enable_execute_command = true/' "$d/modules/platform/ecs.tf"
  expect 1 "G9 ECS exec turned on" "$d"; rm -rf "$d"

  d=$(fresh); sed -i 's|# NO logConfiguration on purpose.*|logConfiguration = { logDriver = "awslogs" }|' "$d/envs/production/break_glass.tf"
  expect 1 "G9 break-glass task logs to CloudWatch" "$d"; rm -rf "$d"

  d=$(fresh); sed -i 's|{ name = "PGPASSWORD", valueFrom = .*|{ name = "PGPASSWORD", value = "x" },|' "$d/envs/production/break_glass.tf"
  expect 1 "G9 break-glass password as plain env" "$d"; rm -rf "$d"

  d=$(fresh); sed -i 's|sid       = "Inspect"|sid = "Inspect"\n    actions = ["secretsmanager:GetSecretValue"]|' "$d/envs/production/break_glass.tf"
  expect 1 "G9 human break-glass role reads secrets" "$d"; rm -rf "$d"

  d=$(fresh); sed -i 's/logging = "NONE"/logging = "DEFAULT"/' "$d/modules/platform/ecs.tf"
  expect 1 "G9 exec session logging on" "$d"; rm -rf "$d"
fi

echo "guardrail tests: $pass passed, $failn failed"
[ "$failn" -eq 0 ]
