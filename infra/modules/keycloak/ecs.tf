# Keycloak on ECS Fargate in the environment's cluster: >= 2 tasks in the private subnets (Fargate spreads them over
# the AZs), production mode (`start`), TLS ends at the load balancers, Infinispan cluster over JDBC_PING (Keycloak 26
# default stack, discovery through its own database: no multicast, no extra service).
#
# Container env carries no secret value: DB password + bootstrap admin come from Secrets Manager (`secrets`).

locals {
  http_port       = 8080
  management_port = 9000 # /health/ready (load balancer health checks); never forwarded to users
  jgroups_ports   = [7800, 57800]

  kc_env = [
    { name = "KC_DB", value = "postgres" },
    # TLS to RDS (rds.force_ssl=1). verify-full needs the RDS CA bundle in the image: open item (README).
    { name = "KC_DB_URL", value = "jdbc:postgresql://${aws_db_instance.keycloak.address}:5432/keycloak?sslmode=require" },
    { name = "KC_DB_USERNAME", value = "keycloak" },
    { name = "KC_HOSTNAME", value = "https://${var.auth_domain}" },
    { name = "KC_HOSTNAME_ADMIN", value = "https://${var.admin_domain}" },
    { name = "KC_HTTP_ENABLED", value = "true" }, # plain HTTP only inside the VPC, between the ALBs and the tasks
    { name = "KC_HTTP_PORT", value = tostring(local.http_port) },
    { name = "KC_PROXY_HEADERS", value = "xforwarded" },
    { name = "KC_HEALTH_ENABLED", value = "true" },
    { name = "KC_METRICS_ENABLED", value = "true" },
    { name = "KC_CACHE", value = "ispn" },
    { name = "KC_CACHE_STACK", value = "jdbc-ping" },
    { name = "KC_FEATURES_DISABLED", value = "impersonation" }, # ADR-0017 KC-7
    { name = "KC_LOG_CONSOLE_OUTPUT", value = "json" },
    # Login events stay in Keycloak's DB (event-feed job); they are NOT copied into CloudWatch (usernames/IPs =
    # personal data, QUALITY §D): the jboss-logging listener logs them at DEBUG only.
    { name = "KC_SPI_EVENTS_LISTENER__JBOSS_LOGGING__SUCCESS_LEVEL", value = "debug" },
    { name = "KC_SPI_EVENTS_LISTENER__JBOSS_LOGGING__ERROR_LEVEL", value = "debug" },
  ]

  kc_secrets = concat(
    [{ name = "KC_DB_PASSWORD", valueFrom = aws_secretsmanager_secret.keycloak["db"].arn }],
    var.bootstrap_admin_enabled ? [
      { name = "KC_BOOTSTRAP_ADMIN_PASSWORD", valueFrom = aws_secretsmanager_secret.keycloak["bootstrap-admin"].arn },
    ] : [],
  )
}

resource "aws_cloudwatch_log_group" "keycloak" {
  name              = "/${var.name}/keycloak"
  retention_in_days = var.log_retention_days
  kms_key_id        = var.logs_kms_key_arn
}

# ---------- IAM: execution role (pull image, write logs, inject ITS secrets only). No task role: Keycloak calls
# no AWS API at runtime. ----------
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

resource "aws_iam_role" "execution" {
  name               = "${local.kc}-ecs-exec"
  assume_role_policy = data.aws_iam_policy_document.ecs_tasks_assume.json
}

resource "aws_iam_role_policy_attachment" "execution_managed" {
  role       = aws_iam_role.execution.name
  policy_arn = "arn:${local.partition}:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy"
}

data "aws_iam_policy_document" "execution_secrets" {
  statement {
    sid     = "OwnKeycloakSecretsOnly"
    actions = ["secretsmanager:GetSecretValue"]
    resources = [
      aws_secretsmanager_secret.keycloak["db"].arn,
      aws_secretsmanager_secret.keycloak["bootstrap-admin"].arn,
    ]
  }
  statement {
    sid       = "KeycloakKeyViaSecretsManager"
    actions   = ["kms:Decrypt"]
    resources = [aws_kms_key.keycloak.arn]
    condition {
      test     = "StringEquals"
      variable = "kms:ViaService"
      values   = ["secretsmanager.${local.region}.amazonaws.com"]
    }
  }
}

resource "aws_iam_role_policy" "execution_secrets" {
  role   = aws_iam_role.execution.id
  policy = data.aws_iam_policy_document.execution_secrets.json
}

# ---------- Security group of the Keycloak tasks ----------
resource "aws_security_group" "tasks" {
  name        = "${local.kc}-tasks"
  description = "Keycloak tasks"
  vpc_id      = var.vpc_id
}

resource "aws_vpc_security_group_ingress_rule" "tasks_from_lb" {
  for_each = {
    public_http       = { sg = aws_security_group.public_lb.id, port = local.http_port }
    public_management = { sg = aws_security_group.public_lb.id, port = local.management_port }
    admin_http        = { sg = aws_security_group.admin_lb.id, port = local.http_port }
    admin_management  = { sg = aws_security_group.admin_lb.id, port = local.management_port }
  }
  security_group_id            = aws_security_group.tasks.id
  referenced_security_group_id = each.value.sg
  ip_protocol                  = "tcp"
  from_port                    = each.value.port
  to_port                      = each.value.port
  description                  = "load balancer ${each.key}"
}

resource "aws_vpc_security_group_ingress_rule" "tasks_cluster" {
  for_each                     = toset([for p in local.jgroups_ports : tostring(p)])
  security_group_id            = aws_security_group.tasks.id
  referenced_security_group_id = aws_security_group.tasks.id
  ip_protocol                  = "tcp"
  from_port                    = tonumber(each.key)
  to_port                      = tonumber(each.key)
  description                  = "Infinispan cluster (JGroups) between Keycloak tasks"
}

resource "aws_vpc_security_group_egress_rule" "tasks_to_db" {
  security_group_id            = aws_security_group.tasks.id
  referenced_security_group_id = aws_security_group.db.id
  ip_protocol                  = "tcp"
  from_port                    = 5432
  to_port                      = 5432
  description                  = "own database"
}

resource "aws_vpc_security_group_egress_rule" "tasks_cluster" {
  for_each                     = toset([for p in local.jgroups_ports : tostring(p)])
  security_group_id            = aws_security_group.tasks.id
  referenced_security_group_id = aws_security_group.tasks.id
  ip_protocol                  = "tcp"
  from_port                    = tonumber(each.key)
  to_port                      = tonumber(each.key)
  description                  = "Infinispan cluster (JGroups)"
}

resource "aws_vpc_security_group_egress_rule" "tasks_https" {
  security_group_id = aws_security_group.tasks.id
  ip_protocol       = "tcp"
  from_port         = 443
  to_port           = 443
  cidr_ipv4         = "0.0.0.0/0"
  description       = "HTTPS via NAT: ECR / image registry, Secrets Manager, CloudWatch Logs"
}

resource "aws_vpc_security_group_egress_rule" "tasks_smtp" {
  security_group_id = aws_security_group.tasks.id
  ip_protocol       = "tcp"
  from_port         = 587
  to_port           = 587
  cidr_ipv4         = "0.0.0.0/0"
  description       = "SMTP submission (STARTTLS) for verify-email / reset mails (realm SMTP settings)"
}

# ---------- Task definition + service ----------
resource "aws_ecs_task_definition" "keycloak" {
  family                   = local.kc
  requires_compatibilities = ["FARGATE"]
  network_mode             = "awsvpc"
  cpu                      = var.cpu
  memory                   = var.memory
  execution_role_arn       = aws_iam_role.execution.arn

  runtime_platform {
    operating_system_family = "LINUX"
    cpu_architecture        = "X86_64"
  }

  container_definitions = jsonencode([{
    name      = "keycloak"
    image     = var.image
    essential = true
    command   = ["start"]
    # The stock image re-augments at `start` (writes under /opt/keycloak/lib): a read-only root filesystem needs a
    # pre-built (`kc.sh build`, `start --optimized`) image — open item in README. The image runs as uid 1000.
    readonlyRootFilesystem = false
    linuxParameters        = { capabilities = { drop = ["ALL"] }, initProcessEnabled = true }
    portMappings = concat(
      [{ containerPort = local.http_port, protocol = "tcp" }, { containerPort = local.management_port, protocol = "tcp" }],
      [for p in local.jgroups_ports : { containerPort = p, protocol = "tcp" }],
    )
    environment = concat(local.kc_env, var.bootstrap_admin_enabled ? [{ name = "KC_BOOTSTRAP_ADMIN_USERNAME", value = "temp-admin" }] : [])
    secrets     = local.kc_secrets
    logConfiguration = {
      logDriver = "awslogs"
      options = {
        awslogs-group         = aws_cloudwatch_log_group.keycloak.name
        awslogs-region        = local.region
        awslogs-stream-prefix = "keycloak"
      }
    }
    stopTimeout = 60
  }])

  # No depends_on on the secret versions (guardrail G13 h: secret_version references live only where written).
  # Ordering is still safe: KC_DB_URL needs the RDS address, and the instance takes minutes, the versions seconds;
  # if a task ever starts too early, ECS retries it.
}

resource "aws_ecs_service" "keycloak" {
  name                              = "keycloak"
  cluster                           = var.ecs_cluster_name
  task_definition                   = aws_ecs_task_definition.keycloak.arn
  desired_count                     = var.desired_count
  launch_type                       = "FARGATE"
  enable_execute_command            = false # no shell into the identity provider
  propagate_tags                    = "SERVICE"
  health_check_grace_period_seconds = 600 # first start re-augments the image (minutes)

  # Rolling update keeps every running instance until the new ones are healthy (never < desired_count).
  deployment_minimum_healthy_percent = 100
  deployment_maximum_percent         = 200

  network_configuration {
    subnets          = var.private_subnet_ids
    security_groups  = [aws_security_group.tasks.id]
    assign_public_ip = false
  }

  deployment_circuit_breaker {
    enable   = true
    rollback = true
  }

  load_balancer {
    target_group_arn = aws_lb_target_group.public.arn
    container_name   = "keycloak"
    container_port   = local.http_port
  }

  load_balancer {
    target_group_arn = aws_lb_target_group.admin.arn
    container_name   = "keycloak"
    container_port   = local.http_port
  }

  depends_on = [aws_lb_listener.public_https, aws_lb_listener.admin_https]
}
