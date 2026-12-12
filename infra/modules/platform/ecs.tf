# Containers: ECR repositories + ECS Fargate services (api, worker, optional browser-runner).
# Terraform creates the services with a first task definition; later releases are rolled out by
# infra/deploy/deploy.sh (new task-definition revision with a new image tag), so Terraform ignores
# task_definition drift on the services.

locals {
  enabled_services = { for k, v in var.services : k => v if v.enabled }
  # T-0075: bootstrap-migrate has a repository (deploy.sh pushes its image with every release, so a reviewed
  # Terraform PR can pin <prefix>/bootstrap-migrate@sha256:<digest>) but is NEVER an ECS service: it is not in
  # var.services, and only the bootstrap state machine runs it (bootstrap.tf). Same settings as api/worker
  # (immutable tags, scan on push, KMS, lifecycle) — guardrail G14.
  ecr_repos = toset(concat(keys(var.services), ["bootstrap-migrate"]))

  common_env = [
    { name = "APP_ENV", value = var.environment },
    { name = "LOG_LEVEL", value = var.log_level },
    # The web app's public origin (always https behind CloudFront). api: the only Origin accepted on
    # state-changing cookie requests; worker (T-0123): QR link <WEB_ORIGIN>/verify/<code> on HR letters.
    { name = "WEB_ORIGIN", value = "https://${var.web_domain}" },
  ]
}

# ---------- ECR ----------
resource "aws_ecr_repository" "this" {
  for_each             = local.ecr_repos
  name                 = "${var.name}/${each.key}"
  image_tag_mutability = "IMMUTABLE"
  image_scanning_configuration {
    scan_on_push = true
  }
  encryption_configuration {
    encryption_type = "KMS"
    kms_key         = aws_kms_key.data.arn
  }
}

# T-0082: api/worker/browser-runner keep the last 30 images. bootstrap-migrate is different: Terraform pins ONE
# digest of it (var.bootstrap_migrate_image) and every release pushes a new one, so a count rule would expire the
# pin after 30 releases. Its rule expires UNTAGGED images only; every pushed release image is tagged (deploy.sh
# tags it with the commit sha, the repository is IMMUTABLE and the deploy role has no ecr:BatchDeleteImage), so
# the pinned digest can never be expired by ECR. Cost: one small image per release is kept.
resource "aws_ecr_lifecycle_policy" "this" {
  for_each   = aws_ecr_repository.this
  repository = each.value.name
  policy = each.key == "bootstrap-migrate" ? jsonencode({
    rules = [{
      rulePriority = 1
      description  = "pinned image repo: expire untagged images only (never a tagged, pinnable release)"
      selection    = { tagStatus = "untagged", countType = "sinceImagePushed", countUnit = "days", countNumber = 14 }
      action       = { type = "expire" }
    }]
    }) : jsonencode({
    rules = [{
      rulePriority = 1
      description  = "keep the last 30 images"
      selection    = { tagStatus = "any", countType = "imageCountMoreThan", countNumber = 30 }
      action       = { type = "expire" }
    }]
  })
}

# ---------- Logs ----------
resource "aws_cloudwatch_log_group" "service" {
  for_each          = var.services
  name              = "/${var.name}/${each.key}"
  retention_in_days = var.log_retention_days
  kms_key_id        = aws_kms_key.logs.arn
}

# Pre-created so RDS exports into an encrypted group with our retention.
resource "aws_cloudwatch_log_group" "rds" {
  name              = "/aws/rds/instance/${var.name}/postgresql"
  retention_in_days = var.log_retention_days
  kms_key_id        = aws_kms_key.logs.arn
}

# ---------- Cluster ----------
resource "aws_ecs_cluster" "this" {
  name = var.name
  setting {
    name  = "containerInsights"
    value = "enabled" # RunningTaskCount metrics → "API stopped" alarm (T-0015)
  }
  # ECS exec is off for every service. The only task that may ever be started with exec is the production
  # break-glass psql task (envs/production/break_glass.tf). Its session output (query results = personal
  # data) must never be copied to CloudWatch/S3: session logging NONE. CloudTrail still records WHO ran
  # ExecuteCommand and when.
  configuration {
    execute_command_configuration {
      logging = "NONE"
    }
  }
}

resource "aws_ecs_cluster_capacity_providers" "this" {
  cluster_name       = aws_ecs_cluster.this.name
  capacity_providers = ["FARGATE"]
  default_capacity_provider_strategy {
    capacity_provider = "FARGATE"
    weight            = 1
  }
}

# ---------- IAM ----------
data "aws_iam_policy_document" "ecs_tasks_assume" {
  statement {
    actions = ["sts:AssumeRole"]
    principals {
      type        = "Service"
      identifiers = ["ecs-tasks.amazonaws.com"]
    }
    condition {
      test     = "StringEquals"
      variable = "aws:SourceAccount"
      values   = [local.account_id]
    }
  }
}

# Execution roles, ONE PER SERVICE (T-0063): ECS uses it to pull the image, write logs and inject the secrets
# of THAT service only. api → app/database-url (app_user), worker → app/worker-database-url (app_worker), any
# other service → no secret. The migrator URL (app/migrator-database-url, role app_migrator = schema owner) is
# readable ONLY by <name>-bootstrap-exec (bootstrap.tf); every service execution role also carries an explicit
# Deny on it, and on <name>/db/role-passwords (T-0071). Before T-0063 one shared role read every app/* secret, so a deploy-role-registered api revision
# could have mapped the migrator URL into a service (issue 2026-12-10_0030). Guardrail G13 keeps it closed.
locals {
  service_db_secret = {
    api    = "app/database-url"
    worker = "app/worker-database-url"
  }
  # Services the GitHub deploy role may roll (and therefore PassRole for): api + worker only.
  deploy_services = [for s in ["api", "worker"] : s if contains(keys(var.services), s)]
}

resource "aws_iam_role" "execution" {
  for_each           = var.services
  name               = "${var.name}-${each.key}-ecs-exec"
  assume_role_policy = data.aws_iam_policy_document.ecs_tasks_assume.json
}

resource "aws_iam_role_policy_attachment" "execution_managed" {
  for_each   = var.services
  role       = aws_iam_role.execution[each.key].name
  policy_arn = "arn:${local.partition}:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy"
}

data "aws_iam_policy_document" "execution_secrets" {
  for_each = var.services

  dynamic "statement" {
    for_each = contains(keys(local.service_db_secret), each.key) ? [1] : []
    content {
      sid       = "OwnDatabaseUrlOnly"
      actions   = ["secretsmanager:GetSecretValue"]
      resources = [aws_secretsmanager_secret.app[local.service_db_secret[each.key]].arn]
    }
  }
  # Defence in depth: even a later Allow added by mistake cannot open the migrator URL to a service.
  statement {
    sid       = "NeverTheMigratorUrl"
    effect    = "Deny"
    actions   = ["secretsmanager:*"]
    resources = [aws_secretsmanager_secret.app["app/migrator-database-url"].arn]
  }
  # T-0071 (security #91 N1): same for the role-passwords secret (passwords of app_user / app_worker /
  # app_migrator — the migrator password is as strong as the migrator URL). Only bootstrap.tf reads it.
  statement {
    sid       = "NeverTheRolePasswords"
    effect    = "Deny"
    actions   = ["secretsmanager:*"]
    resources = [aws_secretsmanager_secret.db_role_passwords.arn]
  }
  # The data key also protects RDS snapshots and the files bucket: Decrypt only when Secrets Manager
  # (task secrets) or ECR (image layers) call KMS for this role, never a direct kms:Decrypt.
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

resource "aws_iam_role_policy" "execution_secrets" {
  for_each = var.services
  role     = aws_iam_role.execution[each.key].id
  policy   = data.aws_iam_policy_document.execution_secrets[each.key].json
}

# One task role per service: least privilege, only what that process does at runtime.
resource "aws_iam_role" "task" {
  for_each           = var.services
  name               = "${var.name}-${each.key}-task"
  assume_role_policy = data.aws_iam_policy_document.ecs_tasks_assume.json
}

data "aws_iam_policy_document" "task" {
  for_each = var.services

  dynamic "statement" {
    for_each = each.value.files_access ? [1] : []
    content {
      sid       = "FilesBucket"
      actions   = ["s3:GetObject", "s3:PutObject", "s3:DeleteObject", "s3:ListBucket"]
      resources = [aws_s3_bucket.files.arn, "${aws_s3_bucket.files.arn}/*"]
    }
  }
  dynamic "statement" {
    for_each = each.value.files_access ? [1] : []
    content {
      sid       = "FilesKey"
      actions   = ["kms:Decrypt", "kms:GenerateDataKey"]
      resources = [aws_kms_key.data.arn]
      condition {
        test     = "StringEquals"
        variable = "kms:ViaService"
        values   = ["s3.${local.region}.amazonaws.com"]
      }
    }
  }
  # Always present so the policy document is never empty; in synthetic environments it also
  # forbids connector secrets outright (CONSTRAINTS §4 staging exception).
  statement {
    sid       = "NoConnectorSecretsInSyntheticEnv"
    effect    = "Deny"
    actions   = ["secretsmanager:*"]
    resources = var.synthetic_data_only ? ["arn:${local.partition}:secretsmanager:*:*:secret:*/connectors/*"] : ["arn:${local.partition}:secretsmanager:*:*:secret:${var.name}/forbidden/*"]
  }
}

resource "aws_iam_role_policy" "task" {
  for_each = var.services
  role     = aws_iam_role.task[each.key].id
  policy   = data.aws_iam_policy_document.task[each.key].json
}

# ---------- Security groups ----------
resource "aws_security_group" "tasks" {
  name        = "${var.name}-tasks"
  description = "ECS tasks of this environment"
  vpc_id      = module.network.vpc_id
}

resource "aws_vpc_security_group_ingress_rule" "tasks_from_alb" {
  security_group_id            = aws_security_group.tasks.id
  referenced_security_group_id = aws_security_group.alb.id
  ip_protocol                  = "tcp"
  from_port                    = var.services["api"].port
  to_port                      = var.services["api"].port
  description                  = "ALB to api"
}

resource "aws_vpc_security_group_ingress_rule" "tasks_internal" {
  security_group_id            = aws_security_group.tasks.id
  referenced_security_group_id = aws_security_group.tasks.id
  ip_protocol                  = "tcp"
  from_port                    = 1024
  to_port                      = 65535
  description                  = "task to task (api/worker to browser-runner)"
}

resource "aws_vpc_security_group_egress_rule" "tasks_all" {
  security_group_id = aws_security_group.tasks.id
  ip_protocol       = "-1"
  cidr_ipv4         = "0.0.0.0/0"
  description       = "outbound (ECR, Secrets Manager, external APIs) via NAT"
}

# ---------- Task definitions + services ----------
resource "aws_ecs_task_definition" "this" {
  for_each                 = var.services
  family                   = "${var.name}-${each.key}"
  requires_compatibilities = ["FARGATE"]
  network_mode             = "awsvpc"
  cpu                      = each.value.cpu
  memory                   = each.value.memory
  execution_role_arn       = aws_iam_role.execution[each.key].arn
  task_role_arn            = aws_iam_role.task[each.key].arn

  runtime_platform {
    operating_system_family = "LINUX"
    cpu_architecture        = "X86_64"
  }

  container_definitions = jsonencode([{
    name                   = each.key
    image                  = "${aws_ecr_repository.this[each.key].repository_url}:${var.image_tag}"
    essential              = true
    readonlyRootFilesystem = true
    user                   = "65532:65532" # = USER of backend/Dockerfile (distroless nonroot); guardrail G12
    linuxParameters        = { capabilities = { drop = ["ALL"] }, initProcessEnabled = true }
    portMappings           = each.value.port > 0 ? [{ containerPort = each.value.port, protocol = "tcp" }] : []
    environment = concat(
      local.common_env,
      each.key == "api" ? [{ name = "API_BIND_ADDR", value = "0.0.0.0:${each.value.port}" }] : [],
    )
    # api → app_user, worker → app_worker (separate secrets, separate DB roles, separate execution roles).
    secrets = var.inject_database_url && contains(keys(local.service_db_secret), each.key) ? [
      { name = "DATABASE_URL", valueFrom = aws_secretsmanager_secret.app[local.service_db_secret[each.key]].arn },
    ] : []
    logConfiguration = {
      logDriver = "awslogs"
      options = {
        awslogs-group         = aws_cloudwatch_log_group.service[each.key].name
        awslogs-region        = local.region
        awslogs-stream-prefix = each.key
      }
    }
    stopTimeout = 30
  }])
}

resource "aws_ecs_service" "this" {
  for_each               = local.enabled_services
  name                   = each.key
  cluster                = aws_ecs_cluster.this.id
  task_definition        = aws_ecs_task_definition.this[each.key].arn
  desired_count          = each.value.desired_count
  launch_type            = "FARGATE"
  enable_execute_command = false # no shell into running containers (no standing human access)
  propagate_tags         = "SERVICE"

  network_configuration {
    subnets          = module.network.private_subnet_ids
    security_groups  = [aws_security_group.tasks.id]
    assign_public_ip = false
  }

  deployment_circuit_breaker {
    enable   = true
    rollback = true
  }

  dynamic "load_balancer" {
    for_each = each.key == "api" ? [1] : []
    content {
      target_group_arn = aws_lb_target_group.api.arn
      container_name   = "api"
      container_port   = each.value.port
    }
  }

  lifecycle {
    ignore_changes = [task_definition]
  }

  depends_on = [aws_lb_listener.https]
}
