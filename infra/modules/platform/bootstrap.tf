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
# Who may start it: only the GitHub deploy role (ecs:RunTask on this family + PassRole of its execution
# role, deploy_role.tf). The task has NO task role: the container gets no AWS credentials at all.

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

  container_definitions = jsonencode([{
    name                   = "bootstrap-migrate"
    image                  = var.bootstrap_migrate_image
    command                = var.bootstrap_migrate_command
    essential              = true
    readonlyRootFilesystem = true
    user                   = "10001"
    linuxParameters        = { capabilities = { drop = ["ALL"] }, initProcessEnabled = true }
    environment = concat(local.common_env, [
      { name = "PGHOST", value = aws_db_instance.this.address },
      { name = "PGPORT", value = "5432" },
      { name = "PGDATABASE", value = local.db_name },
      # TLS is forced by the server (rds.force_ssl). verify-full needs the RDS CA bundle in the image (T-0052).
      { name = "PGSSLMODE", value = "verify-full" },
    ])
    # Every credential: Secrets Manager → ECS → container. Nothing in overrides, nothing typed by a human.
    secrets = [
      { name = "PGUSER", valueFrom = "${aws_db_instance.this.master_user_secret[0].secret_arn}:username::" },
      { name = "PGPASSWORD", valueFrom = "${aws_db_instance.this.master_user_secret[0].secret_arn}:password::" },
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
