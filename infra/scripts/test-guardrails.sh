#!/usr/bin/env bash
# Tests for check-guardrails.sh: the real infra/ must pass, and each seeded violation must fail.
# Usage: infra/scripts/test-guardrails.sh   (run from the repo root)
set -uo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
check="$here/check-guardrails.sh"
infra="$(cd "$here/.." && pwd)"
pass=0; failn=0

expect() { # expect <0|1> <name> <dir>; a seeded test named "G<n> ..." must fail with "FAIL G<n>:" in the output
  local want="$1" name="$2" dir="$3" got gate
  out=$(bash "$check" "$dir" 2>&1); got=$?
  [ "$got" -ne 0 ] && got=1
  gate="${name%% *}"
  if [ "$want" = 1 ] && [ "$got" = 1 ] && [[ "$gate" =~ ^G[0-9]+$ ]] && ! grep -q "FAIL $gate:" <<<"$out"; then
    got="1 (but not from $gate)"
  fi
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

# T-0047 G6 per block / per directory: each of these passed the old per-file / tree-wide check.
d=$(fresh); printf '\nresource "aws_db_instance" "second" {\n  identifier = "x"\n}\n' >> "$d/modules/platform/database.tf"
expect 1 "G6 second DB instance unencrypted in an encrypted file" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_rds_cluster" "x" {\n  cluster_identifier = "x"\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G6 Aurora cluster unencrypted" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/storage_encrypted     = true/storage_encrypted     = var.db_encrypted/' "$d/modules/platform/database.tf"
expect 1 "G6 storage_encrypted from a variable" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_s3_bucket" "files" {\n  bucket = "x"\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G6 bucket whose SSE config lives in another module" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_s3_bucket" "logs" {\n  bucket = "x"\n}\nresource "aws_s3_bucket_server_side_encryption_configuration" "logs" {\n  bucket = aws_s3_bucket.files.id\n}\n' >> "$d/modules/platform/storage.tf"
expect 1 "G6 SSE config named like the bucket but pointing elsewhere" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_cloudwatch_log_group" "y" {\n  name = "y"\n  # kms_key_id = aws_kms_key.logs.arn\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G6 log group whose kms_key_id is only a comment" "$d"; rm -rf "$d"

# T-0047 G9 exec through a variable / expression, in any directory (not only modules + production).
d=$(fresh); sed -i 's/enable_execute_command = false/enable_execute_command = var.allow_exec/' "$d/modules/platform/ecs.tf"
expect 1 "G9 ECS exec from a variable" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/enable_execute_command = false/enable_execute_command = local.debug ? true : false/' "$d/modules/platform/ecs.tf"
expect 1 "G9 ECS exec from a conditional" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_ecs_service" "dbg" {\n  name                   = "dbg"\n  enable_execute_command = true\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G9 ECS exec on in staging" "$d"; rm -rf "$d"

# T-0047 G10 data-key references outside modules/platform.
d=$(fresh); printf '\ndata "aws_iam_policy_document" "leak" {\n  statement {\n    actions   = ["kms:Decrypt"]\n    resources = [module.platform.kms_data_key_arn]\n  }\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G10 env-level data key Decrypt without ViaService" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "leak" {\n  statement {\n    actions   = ["kms:*"]\n    resources = [var.kms_data_key_arn]\n  }\n}\n' >> "$d/monitoring/alerts.tf"
expect 1 "G10 kms:* on the data key variable in monitoring" "$d"; rm -rf "$d"

d=$(fresh); printf '\ndata "aws_iam_policy_document" "leak" {\n  statement {\n    sid       = "BackupServiceDataKey"\n    actions   = ["kms:Decrypt*"]\n    resources = [module.platform.kms_data_key_arn]\n  }\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G10 backup exception sid reused outside monitoring/backup.tf" "$d"; rm -rf "$d"

# T-0049 G11 bootstrap-migrate task.
d=$(fresh); sed -i 's|{ name = "DB_MASTER_PASSWORD", valueFrom = .*|{ name = "DB_MASTER_PASSWORD", value = "x" },|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 bootstrap master password as plain env" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|{ name = "APP_USER_PASSWORD", valueFrom = .*|{ name = "APP_USER_PASSWORD", value = var.app_user_password },|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 bootstrap role password from a variable" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|{ name = "DATABASE_MIGRATOR_URL", valueFrom = .*||' "$d/modules/platform/bootstrap.tf"
sed -i 's|{ name = "APP_ENV", value = var.environment },|{ name = "APP_ENV", value = var.environment },\n      { name = "DATABASE_MIGRATOR_URL", value = local.url },|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 bootstrap migrator URL moved to environment" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|  # no task_role_arn on purpose.*|  task_role_arn = aws_iam_role.execution.arn|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 bootstrap task gets a task role" "$d"; rm -rf "$d"

# PR #60 review B1: the deploy role must not run the task itself, only start the pinned state machine.
d=$(fresh); sed -i 's|      actions   = \["states:StartExecution"\]|      actions   = ["states:StartExecution", "ecs:RunTask"]|' "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role regains ecs:RunTask" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|      resources = \[aws_sfn_state_machine.bootstrap_migrate\[0\].arn\]|      resources = [aws_sfn_state_machine.bootstrap_migrate[0].arn, aws_iam_role.bootstrap_execution[0].arn]|' "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role references the bootstrap execution role" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|      resources = \[aws_sfn_state_machine.bootstrap_migrate\[0\].arn\]|      resources = ["*"]|' "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role may start any state machine" "$d"; rm -rf "$d"

# PR #107 G11-A: the deploy role only starts + reads the state machine; its states: actions are allow-listed.
d=$(fresh); sed -i 's|      actions   = \["states:DescribeStateMachine"\]|      actions   = ["states:DescribeStateMachine", "states:UpdateStateMachine"]|' "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role gets a write action on the bootstrap state machine" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|      actions   = \["states:StartExecution"\]|      actions   = ["states:*"]|' "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role gets states:* on the bootstrap state machine" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|      actions   = \["states:DescribeStateMachine"\]|      actions   = ["states:Describe*"]|' "$d/modules/platform/deploy_role.tf"
expect 1 "G11 deploy role gets a states: action wildcard" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|    resources = \[aws_ecs_task_definition.bootstrap_migrate\[0\].arn\]|    resources = ["arn:${local.partition}:ecs:${local.region}:${local.account_id}:task-definition/${local.bootstrap_family}:*"]|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 state machine role may RunTask any revision of the family" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|          TaskDefinition = aws_ecs_task_definition.bootstrap_migrate\[0\].arn|          TaskDefinition = aws_ecs_task_definition.bootstrap_migrate[0].family|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 state machine runs the family, not the pinned revision" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|          LaunchType     = "FARGATE"|          LaunchType     = "FARGATE"\n          Overrides      = { ContainerOverrides = [] }|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 state machine passes Overrides" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|          LaunchType     = "FARGATE"|          "Overrides.$"  = "$.overrides"|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 state machine reads overrides from the execution input" "$d"; rm -rf "$d"

# Review S2: image contract pinned in the task definition.
d=$(fresh); sed -i '/entryPoint             = \[var.bootstrap_migrate_entrypoint\]/d' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 bootstrap task without entryPoint" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|{ name = "APP_ENV", value = var.environment },|{ name = "APP_ENV", value = var.environment },\n      { name = "PGSSLMODE", value = "prefer" },|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 bootstrap task sets a libpq TLS variable" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|{ name = "APP_ENV", value = var.environment },|{ name = "APP_ENV", value = var.environment },\n      { name = "RUST_LOG", value = "sqlx=trace" },|' "$d/modules/platform/bootstrap.tf"
expect 1 "G11 bootstrap task sets its log level" "$d"; rm -rf "$d"

# T-0053 G12: one container user (image USER 65532) + amd64 builds.
d=$(fresh); sed -i 's|    user                   = "65532:65532" # = USER of backend/Dockerfile (distroless nonroot); guardrail G12|    user                   = "10001"|' "$d/modules/platform/ecs.tf"
expect 1 "G12 api/worker task user differs from the image user" "$d"; rm -rf "$d"

d=$(fresh); sed -i '/    user                   = "65532:65532" # = USER of backend\/Dockerfile (distroless nonroot)$/d' "$d/modules/platform/bootstrap.tf"
expect 1 "G12 bootstrap task without a user (would run as the image default)" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's|--platform linux/amd64|--platform linux/arm64|' "$d/deploy/build-images.sh"
expect 1 "G12 images built for another architecture" "$d"; rm -rf "$d"

# infra/ next to a backend/ whose Dockerfile runs as root (the check reads <infra>/../backend/Dockerfile).
d=$(mktemp -d); mv "$(fresh)" "$d/infra"; mkdir -p "$d/backend"
printf 'FROM x AS runtime-base\nUSER 0:0\n' > "$d/backend/Dockerfile"
expect 1 "G12 Dockerfile USER is not 65532" "$d/infra"; rm -rf "$d"

# T-0063 G13: the migrator URL is for the bootstrap task only.
# (a) the pre-T-0063 shape: a service execution role reads every app/* secret
d=$(fresh); sed -i 's|      resources = \[aws_secretsmanager_secret.app\[local.service_db_secret\[each.key\]\].arn\]|      resources = [for s in aws_secretsmanager_secret.app : s.arn]|' "$d/modules/platform/ecs.tf"
expect 1 "G13 service execution role reads every app secret" "$d"; rm -rf "$d"

# (b) an Allow naming the migrator URL in another policy
d=$(fresh); printf '\ndata "aws_iam_policy_document" "leak" {\n  statement {\n    actions   = ["secretsmanager:GetSecretValue"]\n    resources = [aws_secretsmanager_secret.app["app/migrator-database-url"].arn]\n  }\n}\n' >> "$d/modules/platform/ecs.tf"
expect 1 "G13 Allow on the migrator URL outside the bootstrap policy" "$d"; rm -rf "$d"

# (c) a wildcard secret ARN over app/*
d=$(fresh); printf '\ndata "aws_iam_policy_document" "wide" {\n  statement {\n    actions   = ["secretsmanager:GetSecretValue"]\n    resources = ["arn:aws:secretsmanager:me-central-1:000000000000:secret:dxhr-staging/app/*"]\n  }\n}\n' >> "$d/envs/staging/main.tf"
expect 1 "G13 wildcard read over every app secret" "$d"; rm -rf "$d"

# (d) the api container maps the migrator URL
d=$(fresh); sed -i 's|{ name = "DATABASE_URL", valueFrom = aws_secretsmanager_secret.app\[local.service_db_secret\[each.key\]\].arn },|{ name = "DATABASE_URL", valueFrom = aws_secretsmanager_secret.app["app/migrator-database-url"].arn },|' "$d/modules/platform/ecs.tf"
expect 1 "G13 service container mapped to the migrator URL" "$d"; rm -rf "$d"

# (e) back to one shared execution role
d=$(fresh); sed -i 's|  execution_role_arn       = aws_iam_role.execution\[each.key\].arn|  execution_role_arn       = aws_iam_role.execution["api"].arn|' "$d/modules/platform/ecs.tf"
expect 1 "G13 task definitions share one execution role" "$d"; rm -rf "$d"

# (f) the explicit Deny removed
d=$(fresh); sed -i 's|sid       = "NeverTheMigratorUrl"|sid       = "Removed"|' "$d/modules/platform/ecs.tf"
expect 1 "G13 execution roles lose the migrator Deny" "$d"; rm -rf "$d"

# (g) deploy role may pass every execution role
d=$(fresh); sed -i 's|    resources = concat(\[for s in local.deploy_services : aws_iam_role.execution\[s\].arn\], \[for s in local.deploy_services : aws_iam_role.task\[s\].arn\])|    resources = concat([for r in aws_iam_role.execution : r.arn], [for s in local.deploy_services : aws_iam_role.task[s].arn])|' "$d/modules/platform/deploy_role.tf"
expect 1 "G13 deploy role passes every execution role" "$d"; rm -rf "$d"

if [ -d "$infra/envs/production" ]; then
  d=$(fresh); sed -i '/    migrator    = aws_cloudwatch_event_rule.migrator_url_read.name/d' "$d/envs/production/break_glass.tf"
  expect 1 "G13 production migrator-URL alert has no target" "$d"; rm -rf "$d"
fi

# T-0075 G14: ECR repositories (immutable, scanned, KMS, lifecycle) incl. bootstrap-migrate, which is never a service.
d=$(fresh); sed -i 's/image_tag_mutability = "IMMUTABLE"/image_tag_mutability = "MUTABLE"/' "$d/modules/platform/ecs.tf"
expect 1 "G14 ECR repository with mutable tags" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/scan_on_push = true/scan_on_push = false/' "$d/modules/platform/ecs.tf"
expect 1 "G14 ECR repository without scan on push" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/encryption_type = "KMS"/encryption_type = "AES256"/' "$d/modules/platform/ecs.tf"
expect 1 "G14 ECR repository without KMS" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_ecr_repository" "extra" {\n  name = "x"\n}\n' >> "$d/modules/platform/storage.tf"
expect 1 "G14 second ECR repository without the settings" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/  ecr_repos = toset(concat(keys(var.services), \["bootstrap-migrate"\]))/  ecr_repos = toset(keys(var.services))/' "$d/modules/platform/ecs.tf"
expect 1 "G14 no repository for the bootstrap-migrate image" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/  for_each   = aws_ecr_repository.this/  for_each   = { for k, r in aws_ecr_repository.this : k => r if k != "bootstrap-migrate" }/' "$d/modules/platform/ecs.tf"
expect 1 "G14 lifecycle policy skips a repository" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/for s in \["api", "worker"\] : s if/for s in ["api", "worker", "bootstrap-migrate"] : s if/' "$d/modules/platform/ecs.tf"
expect 1 "G14 bootstrap-migrate rolled as a deploy service" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/^    worker = {$/    bootstrap-migrate = {\n      enabled = true\n    }\n    worker = {/' "$d/envs/staging/main.tf"
expect 1 "G14 bootstrap-migrate declared as an ECS service" "$d"; rm -rf "$d"

d=$(fresh); sed -i 's/^image_only="bootstrap-migrate"$/image_only=""/' "$d/deploy/deploy.sh"
expect 1 "G14 deploy.sh stops pushing the bootstrap image" "$d"; rm -rf "$d"

# PR #124 B1: bootstrap_migrate_image digest-only in the module and both roots.
for v in modules/platform/variables.tf envs/staging/variables.tf envs/production/variables.tf; do
  d=$(fresh); sed -i 's#\[a-z0-9._/-\]+@sha256:\[0-9a-f\]{64}\$"#[a-z0-9._/-]+(:[A-Za-z0-9._-]+|@sha256:[0-9a-f]{64})$"#' "$d/$v"
  expect 1 "G14 bootstrap_migrate_image accepts a tag pin ($v)" "$d"; rm -rf "$d"
done

d=$(fresh); printf '\naws ecs run-task --cluster c --task-definition dxhr-staging-bootstrap-migrate --overrides file://o.json\n' >> "$d/deploy/README.md"
expect 1 "G11 run-task with overrides in a runbook" "$d"; rm -rf "$d"

d=$(fresh); printf '\nresource "aws_secretsmanager_secret_version" "x" {\n  secret_id        = "x"\n  secret_string_wo = "hunter2hunter2"\n}\n' >> "$d/modules/platform/secrets.tf"
expect 1 "G4 literal write-only secret value" "$d"; rm -rf "$d"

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

  # P1: a second provider region (disaster-recovery alias outside KSA)
  d=$(fresh); printf '\nprovider "aws" {\n  alias  = "dr"\n  region = "eu-west-1"\n}\n' >> "$d/envs/production/main.tf"
  expect 1 "G7 second provider region in production" "$d"; rm -rf "$d"

  # P1b: the certificate alias re-pointed away from us-east-1
  d=$(fresh); sed -i 's/region              = "us-east-1"/region              = "eu-central-1"/' "$d/envs/production/main.tf"
  expect 1 "G7 us_east_1 alias pinned to another region" "$d"; rm -rf "$d"

  # P3: S3 replication of the files bucket
  d=$(fresh); printf '\nresource "aws_s3_bucket_replication_configuration" "files" {\n  bucket = "x"\n  role   = "x"\n}\n' >> "$d/envs/production/main.tf"
  expect 1 "G7 S3 replication in production" "$d"; rm -rf "$d"

  # P4: RDS automated-backup replication
  d=$(fresh); printf '\nresource "aws_db_instance_automated_backups_replication" "dr" {\n  source_db_instance_arn = "x"\n}\n' >> "$d/envs/production/main.tf"
  expect 1 "G7 RDS backup replication in production" "$d"; rm -rf "$d"

  # P5: backup copy_action inside the shared platform module (production consumes it)
  d=$(fresh); printf '\nresource "aws_backup_plan" "dr" {\n  rule {\n    copy_action { destination_vault_arn = "x" }\n  }\n}\n' >> "$d/modules/platform/database.tf"
  expect 1 "G7 cross-region copy in modules/platform" "$d"; rm -rf "$d"

  # Read replica in a module
  d=$(fresh); printf '\nresource "aws_db_instance" "replica" {\n  replicate_source_db = "x"\n  storage_encrypted   = true\n}\n' >> "$d/modules/platform/database.tf"
  expect 1 "G7 read replica in modules/platform" "$d"; rm -rf "$d"

  # AWS provider v6 resource-level region override
  d=$(fresh); printf '\nresource "aws_s3_bucket" "elsewhere" {\n  region = "eu-west-1"\n  bucket = "x"\n}\nresource "aws_s3_bucket_server_side_encryption_configuration" "elsewhere" {\n  bucket = aws_s3_bucket.elsewhere.id\n}\n' >> "$d/modules/platform/storage.tf"
  expect 1 "G7 resource-level region override" "$d"; rm -rf "$d"

  # Hard deny-list removed from the region validation
  d=$(fresh); sed -i 's/!can(regex(local.non_ksa_region_regex, var.aws_region))/true/' "$d/envs/production/variables.tf"
  expect 1 "G7 production region deny-list not applied" "$d"; rm -rf "$d"

  # verify-region.sh drifts from the Terraform deny-list
  d=$(fresh); sed -i 's/me-(central|south)-1|//' "$d/envs/production/verify-region.sh"
  expect 1 "G7 verify-region.sh deny-list differs" "$d"; rm -rf "$d"

  # P7 / P8: literal passwords in a container env value / inside a DB URL
  d=$(fresh); printf '\nlocals { env = [{ name = "DB_PASSWORD", value = "hunter2hunter2" }] }\n' >> "$d/envs/production/main.tf"
  expect 1 "G4 literal *PASSWORD env value" "$d"; rm -rf "$d"

  d=$(fresh); printf '\nlocals { url = "postgres://app_user:S3cretS3cret@db.internal:5432/x" }\n' >> "$d/envs/production/main.tf"
  expect 1 "G4 credentials inside a URL" "$d"; rm -rf "$d"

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

  # Review S1: bootstrap exec role excluded from the secret-read alert, but its replacement alert dropped.
  d=$(fresh); sed -i '/    bs_run      = aws_cloudwatch_event_rule.bootstrap_run_outside_state_machine.name/d' "$d/envs/production/break_glass.tf"
  expect 1 "G11 bootstrap run-outside-state-machine alert has no target" "$d"; rm -rf "$d"

  d=$(fresh); sed -i 's/"bootstrap_definition_changed"/"bootstrap_changed_renamed"/' "$d/envs/production/break_glass.tf"
  expect 1 "G11 bootstrap definition-changed alert missing" "$d"; rm -rf "$d"
fi

echo "guardrail tests: $pass passed, $failn failed"
[ "$failn" -eq 0 ]
