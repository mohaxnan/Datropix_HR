# One-off DB bootstrap + migration task (T-0049): the only path that creates the DB roles and runs migrations
# in an environment whose RDS is private (no bastion, no ECS exec). Used by staging and production alike.
#
# What it does, once per environment (and again after a password rotation or for later migrations):
#   1. as the RDS master user: run backend/crates/db/bootstrap/roles.sql (idempotent);
#   2. set the passwords of app_user / app_worker / app_migrator from the "db/role-passwords" secret;
#   3. run `migrate` as app_migrator (DATABASE_MIGRATOR_URL).
#
# Secrets: every credential reaches the container ONLY through `secrets.valueFrom` (ECS reads Secrets
# Manager at start). Never via RunTask overrides: CloudTrail keeps request parameters for 400 days.
# Guardrail G11 (infra/scripts/check-guardrails.sh) enforces this.
#
# Passwords: generated as an EPHEMERAL value (hashicorp/random, locally on the operator machine; the AWS
# variant cannot be mocked in `terraform test`) and written with write-only arguments, so no password or DB URL is ever in the plan, the state or git. The same apply writes
# the passwords secret and the three URL secrets from the same ephemeral values. Rotation = bump
# var.db_role_password_version, apply, run this task again, then roll the api/worker services.
#
# Output: the container prints step names and exit status only, never SQL results or row data (contract in
# the T-0049 card for the image built by T-0052). RDS logs DDL (`log_statement = ddl`), and ALTER ROLE is DDL:
# the container must send each password as a client-side SCRAM-SHA-256 verifier, never as plaintext, so the
# RDS log in CloudWatch never holds a usable password.
#
# Who may start it (PR #60 review B1): NOBODY runs this task directly. The only principal with ecs:RunTask on
# it is the Step Functions role below, and only on the EXACT task-definition revision Terraform registered
# (ARN with revision, not "<family>:*"). The state machine passes no overrides and reads nothing from its
# execution input. The GitHub deploy role may only states:StartExecution / DescribeExecution, and read the
# definition (DescribeStateMachine, T-0069 migration guard), on that one state machine (deploy_role.tf): it
# has no ecs:RunTask and no PassRole on the bootstrap execution role, so
# it can neither register a revision that uses that role nor run anything else with the master secret.
# A new image or command reaches the task only through a reviewed Terraform apply. Guardrail G11 checks it.
# The task has NO task role: the container gets no AWS credentials at all.

locals {
  bootstrap_enabled = var.bootstrap_migrate_image != null
  bootstrap_family  = "${var.name}-bootstrap-migrate"
  db_login_roles = {
    app_user     = "app/database-url"
    app_worker   = "app/worker-database-url"
    app_migrator = "app/migrator-database-url"
  }
  db_name = "datropix"
}

# ---------- Role passwords (ephemeral → write-only) ----------
ephemeral "random_password" "db_role" {
  for_each = local.db_login_roles
  length   = 40
  special  = false # URL-safe: the value goes into postgres:// URLs unescaped (40 alphanumerics ≈ 238 bits)
}

resource "aws_secretsmanager_secret" "db_role_passwords" {
  name                    = "${var.name}/db/role-passwords"
  description             = "Passwords of app_user / app_worker / app_migrator (JSON keys = role names). Read only by the bootstrap-migrate task."
  kms_key_id              = aws_kms_key.data.arn
  recovery_window_in_days = var.environment == "production" ? 30 : 7
}

resource "aws_secretsmanager_secret_version" "db_role_passwords" {
  secret_id                = aws_secretsmanager_secret.db_role_passwords.id
  secret_string_wo         = jsonencode({ for role, _ in local.db_login_roles : role => ephemeral.random_password.db_role[role].result })
  secret_string_wo_version = var.db_role_password_version
}

# The three runtime URLs (secrets.tf names) get their values here, from the same ephemeral passwords.
resource "aws_secretsmanager_secret_version" "app_database_url" {
  for_each                 = local.db_login_roles
  secret_id                = aws_secretsmanager_secret.app[each.value].id
  secret_string_wo         = "postgres://${each.key}:${ephemeral.random_password.db_role[each.key].result}@${aws_db_instance.this.address}:5432/${local.db_name}?sslmode=verify-full"
  secret_string_wo_version = var.db_role_password_version
}

# ---------- Execution role: ECS (not a human) reads the secrets and injects them ----------
resource "aws_iam_role" "bootstrap_execution" {
  count              = local.bootstrap_enabled ? 1 : 0
  name               = "${var.name}-bootstrap-exec"
  assume_role_policy = data.aws_iam_policy_document.ecs_tasks_assume.json
}

resource "aws_iam_role_policy_attachment" "bootstrap_execution_managed" {
  count      = local.bootstrap_enabled ? 1 : 0
  role       = aws_iam_role.bootstrap_execution[0].name
  policy_arn = "arn:${local.partition}:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy"
}

data "aws_iam_policy_document" "bootstrap_execution" {
  count = local.bootstrap_enabled ? 1 : 0
  statement {
    sid     = "BootstrapSecretsForInjection"
    actions = ["secretsmanager:GetSecretValue"]
    resources = [
      aws_db_instance.this.master_user_secret[0].secret_arn,
      aws_secretsmanager_secret.db_role_passwords.arn,
      aws_secretsmanager_secret.app["app/migrator-database-url"].arn,
    ]
  }
  statement {
    sid       = "DataKeyViaSecretsAndEcr"
    actions   = ["kms:Decrypt"]
    resources = [aws_kms_key.data.arn]
    condition {
      test     = "StringEquals"
      variable = "kms:ViaService"
      values   = ["secretsmanager.${local.region}.amazonaws.com", "ecr.${local.region}.amazonaws.com"]
    }
  }
  dynamic "statement" {
    for_each = var.synthetic_data_only ? [1] : []
    content {
      sid       = "NoConnectorSecretsInSyntheticEnv"
      effect    = "Deny"
      actions   = ["secretsmanager:*"]
      resources = ["arn:${local.partition}:secretsmanager:*:*:secret:*/connectors/*"]
    }
  }
}

resource "aws_iam_role_policy" "bootstrap_execution" {
  count  = local.bootstrap_enabled ? 1 : 0
  role   = aws_iam_role.bootstrap_execution[0].id
  policy = data.aws_iam_policy_document.bootstrap_execution[0].json
}

# ---------- Logs: step names + exit status only ----------
resource "aws_cloudwatch_log_group" "bootstrap" {
  count             = local.bootstrap_enabled ? 1 : 0
  name              = "/${var.name}/bootstrap-migrate"
  retention_in_days = var.log_retention_days
  kms_key_id        = aws_kms_key.logs.arn
}

# ---------- The task definition ----------
resource "aws_ecs_task_definition" "bootstrap_migrate" {
  count                    = local.bootstrap_enabled ? 1 : 0
  family                   = local.bootstrap_family
  requires_compatibilities = ["FARGATE"]
  network_mode             = "awsvpc"
  cpu                      = 256
  memory                   = 512
  execution_role_arn       = aws_iam_role.bootstrap_execution[0].arn
  # no task_role_arn on purpose: the container needs no AWS API access

  runtime_platform {
    operating_system_family = "LINUX"
    cpu_architecture        = "X86_64"
  }

  # Image contract (issue 2026-12-09_0300, review S2): the binary is the entryPoint (RunTask overrides can
  # change `command` but never `entryPoint`), it takes NO arguments and rejects unknown ones. Host, port,
  # database and TLS come from the DATABASE_MIGRATOR_URL secret and constants compiled into the binary
  # (verify-full, CA file /etc/ssl/certs/rds-global-bundle.pem, require_auth=scram-sha-256); it ignores every
  # PG* / *SSL* environment variable, and its log level is fixed (no LOG_LEVEL / RUST_LOG, no statement logs).
  # That is why no PG* variable and no LOG_LEVEL is set here: the master login uses non-libpq names.
  container_definitions = jsonencode([{
    name                   = "bootstrap-migrate"
    image                  = var.bootstrap_migrate_image
    entryPoint             = [var.bootstrap_migrate_entrypoint]
    command                = []
    essential              = true
    readonlyRootFilesystem = true
    user                   = "65532:65532" # = USER of backend/Dockerfile (distroless nonroot)
    linuxParameters        = { capabilities = { drop = ["ALL"] }, initProcessEnabled = true }
    environment = [
      { name = "APP_ENV", value = var.environment },
    ]
    # Every credential: Secrets Manager → ECS → container. Nothing in overrides, nothing typed by a human.
    secrets = [
      { name = "DB_MASTER_USER", valueFrom = "${aws_db_instance.this.master_user_secret[0].secret_arn}:username::" },
      { name = "DB_MASTER_PASSWORD", valueFrom = "${aws_db_instance.this.master_user_secret[0].secret_arn}:password::" },
      { name = "APP_USER_PASSWORD", valueFrom = "${aws_secretsmanager_secret.db_role_passwords.arn}:app_user::" },
      { name = "APP_WORKER_PASSWORD", valueFrom = "${aws_secretsmanager_secret.db_role_passwords.arn}:app_worker::" },
      { name = "APP_MIGRATOR_PASSWORD", valueFrom = "${aws_secretsmanager_secret.db_role_passwords.arn}:app_migrator::" },
      { name = "DATABASE_MIGRATOR_URL", valueFrom = aws_secretsmanager_secret.app["app/migrator-database-url"].arn },
    ]
    logConfiguration = {
      logDriver = "awslogs"
      options = {
        awslogs-group         = aws_cloudwatch_log_group.bootstrap[0].name
        awslogs-region        = local.region
        awslogs-stream-prefix = "bootstrap"
      }
    }
    stopTimeout = 30
  }])

  # The passwords must exist before the first run can succeed.
  depends_on = [aws_secretsmanager_secret_version.db_role_passwords, aws_secretsmanager_secret_version.app_database_url]
}

# ---------- The only way to run it: a Terraform-owned state machine (review B1) ----------
locals {
  bootstrap_sm_name = local.bootstrap_family
  bootstrap_sm_arn  = "arn:${local.partition}:states:${local.region}:${local.account_id}:stateMachine:${local.bootstrap_sm_name}"
}

data "aws_iam_policy_document" "bootstrap_sfn_assume" {
  statement {
    actions = ["sts:AssumeRole"]
    principals {
      type        = "Service"
      identifiers = ["states.amazonaws.com"]
    }
    condition {
      test     = "StringEquals"
      variable = "aws:SourceAccount"
      values   = [local.account_id]
    }
    condition {
      test     = "ArnEquals"
      variable = "aws:SourceArn"
      values   = [local.bootstrap_sm_arn]
    }
  }
}

resource "aws_iam_role" "bootstrap_sfn" {
  count              = local.bootstrap_enabled ? 1 : 0
  name               = "${var.name}-bootstrap-sfn"
  assume_role_policy = data.aws_iam_policy_document.bootstrap_sfn_assume.json
}

data "aws_iam_policy_document" "bootstrap_sfn" {
  count = local.bootstrap_enabled ? 1 : 0
  # Exactly the revision Terraform registered. A revision registered by anyone else is not runnable here.
  statement {
    sid       = "RunPinnedBootstrapRevision"
    actions   = ["ecs:RunTask"]
    resources = [aws_ecs_task_definition.bootstrap_migrate[0].arn]
    condition {
      test     = "ArnEquals"
      variable = "ecs:cluster"
      values   = [aws_ecs_cluster.this.arn]
    }
  }
  statement {
    sid       = "TrackBootstrapTask"
    actions   = ["ecs:DescribeTasks", "ecs:StopTask"]
    resources = ["arn:${local.partition}:ecs:${local.region}:${local.account_id}:task/${aws_ecs_cluster.this.name}/*"]
  }
  statement {
    sid       = "PassBootstrapExecutionRole"
    actions   = ["iam:PassRole"]
    resources = [aws_iam_role.bootstrap_execution[0].arn]
    condition {
      test     = "StringEquals"
      variable = "iam:PassedToService"
      values   = ["ecs-tasks.amazonaws.com"]
    }
  }
  # ecs:runTask.sync waits on this Step Functions-managed EventBridge rule.
  statement {
    sid       = "SyncIntegrationRule"
    actions   = ["events:PutTargets", "events:PutRule", "events:DescribeRule"]
    resources = ["arn:${local.partition}:events:${local.region}:${local.account_id}:rule/StepFunctionsGetEventsForECSTaskRule"]
  }
}

resource "aws_iam_role_policy" "bootstrap_sfn" {
  count  = local.bootstrap_enabled ? 1 : 0
  role   = aws_iam_role.bootstrap_sfn[0].id
  policy = data.aws_iam_policy_document.bootstrap_sfn[0].json
}

# Every parameter is a constant from Terraform: no ".$" path reads the execution input, no Overrides.
# The deploy role's StartExecution input is therefore ignored. Exit code != 0 → the execution FAILS.
resource "aws_sfn_state_machine" "bootstrap_migrate" {
  count    = local.bootstrap_enabled ? 1 : 0
  name     = local.bootstrap_sm_name
  role_arn = aws_iam_role.bootstrap_sfn[0].arn
  type     = "STANDARD"
  definition = jsonencode({
    Comment = "Runs the Terraform-pinned bootstrap-migrate revision (T-0049). No overrides, no input."
    StartAt = "RunBootstrapMigrate"
    States = {
      RunBootstrapMigrate = {
        Type     = "Task"
        Resource = "arn:${local.partition}:states:::ecs:runTask.sync"
        Parameters = {
          Cluster        = aws_ecs_cluster.this.arn
          TaskDefinition = aws_ecs_task_definition.bootstrap_migrate[0].arn
          LaunchType     = "FARGATE"
          NetworkConfiguration = {
            AwsvpcConfiguration = {
              Subnets        = module.network.private_subnet_ids
              SecurityGroups = [aws_security_group.tasks.id]
              AssignPublicIp = "DISABLED"
            }
          }
        }
        ResultSelector = { "ExitCode.$" = "$.Containers[0].ExitCode" }
        TimeoutSeconds = 1800
        Next           = "ExitCodeIsZero"
      }
      ExitCodeIsZero = {
        Type    = "Choice"
        Choices = [{ Variable = "$.ExitCode", NumericEquals = 0, Next = "Done" }]
        Default = "Failed"
      }
      Done   = { Type = "Succeed" }
      Failed = { Type = "Fail", Error = "BootstrapMigrateFailed", Cause = "bootstrap-migrate exited non-zero; see /${var.name}/bootstrap-migrate" }
    }
  })
}
