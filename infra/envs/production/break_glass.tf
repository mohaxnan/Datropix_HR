# "No human has standing DB access" (T-0024):
#   - RDS is private (no public IP), reachable only from this environment's ECS tasks (security group).
#   - The RDS master password is generated and held by RDS in Secrets Manager; nobody knows it.
#   - The app connects as app_user / app_worker (no superuser, no BYPASSRLS).
#   - ECS exec is off (no shell into containers); no IAM users with keys; the deploy role cannot read secrets.
#
# Break-glass = the ONLY human path to the database, for an emergency or a restore:
#   assume role "<name>-break-glass" (MFA required, 1 h max) → start ONE task from the dedicated
#   "<name>-break-glass-psql" task definition with ECS exec enabled for that task only → `psql` inside it
#   (runbook in README.md). The human never sees the master password: ECS injects it into the container from
#   Secrets Manager (secrets.valueFrom) — it is never in RunTask overrides (CloudTrail keeps request
#   parameters for 400 days). The container has NO log driver and exec session logging is NONE, so query
#   output (personal data) never reaches CloudWatch. Every use is recorded by CloudTrail and alerts the Owner
#   at once (EventBridge rules below). Nobody can assume the role unless listed in var.break_glass_principal_arns.

data "aws_iam_policy_document" "break_glass_assume" {
  statement {
    actions = ["sts:AssumeRole", "sts:TagSession"]
    principals {
      type        = "AWS"
      identifiers = length(var.break_glass_principal_arns) > 0 ? var.break_glass_principal_arns : ["arn:aws:iam::${var.aws_account_id}:root"]
    }
    condition {
      test     = "Bool"
      variable = "aws:MultiFactorAuthPresent"
      values   = ["true"]
    }
    condition {
      test     = "NumericLessThan"
      variable = "aws:MultiFactorAuthAge"
      values   = ["3600"]
    }
    # With an empty list nobody may assume the role (the root principal alone never matches this tag).
    dynamic "condition" {
      for_each = length(var.break_glass_principal_arns) > 0 ? [] : [1]
      content {
        test     = "StringEquals"
        variable = "aws:PrincipalTag/break-glass"
        values   = ["disabled-no-principal-configured"]
      }
    }
  }
}

resource "aws_iam_role" "break_glass" {
  name                 = "${local.name}-break-glass"
  description          = "Emergency DB access. MFA, 1 h, every use alerts the Owner. Runbook: infra/envs/production/README.md"
  assume_role_policy   = data.aws_iam_policy_document.break_glass_assume.json
  max_session_duration = 3600
}

locals {
  ecs_cluster_arn       = "arn:aws:ecs:${var.aws_region}:${var.aws_account_id}:cluster/${module.platform.ecs_cluster_name}"
  break_glass_family    = "${local.name}-break-glass-psql"
  break_glass_container = "psql"
}

# The human role holds NO secret read and NO kms:Decrypt: it can only start/stop/exec into the one
# break-glass task definition.
data "aws_iam_policy_document" "break_glass" {
  statement {
    sid       = "Inspect"
    actions   = ["rds:Describe*", "ecs:Describe*", "ecs:List*", "logs:GetLogEvents", "logs:FilterLogEvents"]
    resources = ["*"]
  }
  statement {
    sid       = "RunBreakGlassTaskOnly"
    actions   = ["ecs:RunTask"]
    resources = ["arn:aws:ecs:${var.aws_region}:${var.aws_account_id}:task-definition/${local.break_glass_family}:*"]
    condition {
      test     = "ArnEquals"
      variable = "ecs:cluster"
      values   = [local.ecs_cluster_arn]
    }
  }
  statement {
    sid       = "StopTask"
    actions   = ["ecs:StopTask"]
    resources = ["*"]
    condition {
      test     = "ArnEquals"
      variable = "ecs:cluster"
      values   = [local.ecs_cluster_arn]
    }
  }
  statement {
    sid       = "ExecIntoPsqlContainerOnly"
    actions   = ["ecs:ExecuteCommand"]
    resources = [local.ecs_cluster_arn, "arn:aws:ecs:${var.aws_region}:${var.aws_account_id}:task/${module.platform.ecs_cluster_name}/*"]
    condition {
      test     = "StringEquals"
      variable = "ecs:container-name"
      values   = [local.break_glass_container]
    }
  }
  statement {
    sid       = "PassBreakGlassTaskRolesOnly"
    actions   = ["iam:PassRole"]
    resources = [aws_iam_role.break_glass_task_execution.arn, aws_iam_role.break_glass_task.arn]
    condition {
      test     = "StringEquals"
      variable = "iam:PassedToService"
      values   = ["ecs-tasks.amazonaws.com"]
    }
  }
}

resource "aws_iam_role_policy" "break_glass" {
  role   = aws_iam_role.break_glass.id
  policy = data.aws_iam_policy_document.break_glass.json
}

# ---------- The break-glass psql task ----------
data "aws_iam_policy_document" "ecs_tasks_assume" {
  statement {
    actions = ["sts:AssumeRole"]
    principals {
      type        = "Service"
      identifiers = ["ecs-tasks.amazonaws.com"]
    }
  }
}

# Execution role: ECS (not a human) reads the master secret and injects it into the container.
resource "aws_iam_role" "break_glass_task_execution" {
  name               = "${local.name}-break-glass-exec"
  assume_role_policy = data.aws_iam_policy_document.ecs_tasks_assume.json
}

data "aws_iam_policy_document" "break_glass_task_execution" {
  statement {
    sid       = "MasterSecretForInjection"
    actions   = ["secretsmanager:GetSecretValue"]
    resources = [module.platform.db_master_secret_arn]
  }
  statement {
    sid       = "DataKeyViaSecretsManager"
    actions   = ["kms:Decrypt"]
    resources = [module.platform.kms_data_key_arn]
    condition {
      test     = "StringEquals"
      variable = "kms:ViaService"
      values   = ["secretsmanager.${var.aws_region}.amazonaws.com"]
    }
  }
}

resource "aws_iam_role_policy" "break_glass_task_execution" {
  role   = aws_iam_role.break_glass_task_execution.id
  policy = data.aws_iam_policy_document.break_glass_task_execution.json
}

# Task role: only the SSM channels ECS exec needs. No AWS data access at all.
resource "aws_iam_role" "break_glass_task" {
  name               = "${local.name}-break-glass-task"
  assume_role_policy = data.aws_iam_policy_document.ecs_tasks_assume.json
}

data "aws_iam_policy_document" "break_glass_task" {
  statement {
    sid = "EcsExecChannels"
    actions = [
      "ssmmessages:CreateControlChannel", "ssmmessages:CreateDataChannel",
      "ssmmessages:OpenControlChannel", "ssmmessages:OpenDataChannel",
    ]
    resources = ["*"] # these actions do not support resource-level scoping
  }
}

resource "aws_iam_role_policy" "break_glass_task" {
  role   = aws_iam_role.break_glass_task.id
  policy = data.aws_iam_policy_document.break_glass_task.json
}

resource "aws_ecs_task_definition" "break_glass_psql" {
  family                   = local.break_glass_family
  requires_compatibilities = ["FARGATE"]
  network_mode             = "awsvpc"
  cpu                      = 256
  memory                   = 512
  execution_role_arn       = aws_iam_role.break_glass_task_execution.arn
  task_role_arn            = aws_iam_role.break_glass_task.arn

  container_definitions = jsonencode([{
    name      = local.break_glass_container
    image     = var.break_glass_psql_image
    essential = true
    # Idle until a human execs in; the task ends by itself after 1 h (= the role's max session).
    command                = ["sleep", "3600"]
    user                   = "70" # postgres user of the alpine image, not root
    readonlyRootFilesystem = true
    linuxParameters        = { capabilities = { drop = ["ALL"] }, initProcessEnabled = true }
    environment = [
      { name = "PGHOST", value = module.platform.db_address },
      { name = "PGPORT", value = "5432" },
      { name = "PGDATABASE", value = "datropix" },
      # TLS is forced by the server (rds.force_ssl). verify-full needs the RDS CA bundle in the image:
      # follow-up when we build our own psql image; until then encrypted, server not pinned.
      { name = "PGSSLMODE", value = "require" },
      { name = "PSQL_HISTORY", value = "/dev/null" }, # no query history on disk
    ]
    # Master credentials come from Secrets Manager at start; never in overrides, never typed by a human.
    secrets = [
      { name = "PGUSER", valueFrom = "${module.platform.db_master_secret_arn}:username::" },
      { name = "PGPASSWORD", valueFrom = "${module.platform.db_master_secret_arn}:password::" },
    ]
    # NO logConfiguration on purpose: nothing this container prints (query results) goes to CloudWatch.
  }])
}

# ---------- Alert on every use ----------
# state = ENABLED_WITH_ALL_CLOUDTRAIL_MANAGEMENT_EVENTS: with plain ENABLED, EventBridge does not deliver
# read-only management events (GetSecretValue, Describe*, ...) and these rules would stay silent.
# First-apply check (README): assume break-glass, start the task, confirm the e-mails arrive.
resource "aws_cloudwatch_event_rule" "break_glass_used" {
  name        = "${local.name}-break-glass-used"
  state       = "ENABLED_WITH_ALL_CLOUDTRAIL_MANAGEMENT_EVENTS"
  description = "Any API call made with the break-glass role, or anyone reading a secret outside the app"
  event_pattern = jsonencode({
    "detail-type" = ["AWS API Call via CloudTrail"]
    detail = {
      userIdentity = {
        sessionContext = {
          sessionIssuer = { userName = [aws_iam_role.break_glass.name] }
        }
      }
    }
  })
}

resource "aws_cloudwatch_event_rule" "break_glass_assumed" {
  name        = "${local.name}-break-glass-assumed"
  state       = "ENABLED_WITH_ALL_CLOUDTRAIL_MANAGEMENT_EVENTS"
  description = "The break-glass role was assumed (regional STS endpoint)"
  event_pattern = jsonencode({
    source        = ["aws.sts"]
    "detail-type" = ["AWS API Call via CloudTrail"]
    detail = {
      eventName         = ["AssumeRole"]
      requestParameters = { roleArn = [aws_iam_role.break_glass.arn] }
    }
  })
}

# Any human (not a per-service ECS execution role, T-0063, nor the bootstrap execution role) reading an app or
# master DB secret.
# The bootstrap execution role reads the master secret on EVERY deploy (bootstrap-migrate runs before each
# service roll), so it is excluded here (review S1) and watched by the two bootstrap rules below instead:
# that role can only be used by the Terraform-pinned task, and only the state machine may run it.
locals {
  bootstrap_exec_role = "${local.name}-bootstrap-exec"
  bootstrap_sfn_role  = "${local.name}-bootstrap-sfn"
  bootstrap_family    = "${local.name}-bootstrap-migrate"
}

resource "aws_cloudwatch_event_rule" "secret_read_by_human" {
  name        = "${local.name}-secret-read-by-human"
  state       = "ENABLED_WITH_ALL_CLOUDTRAIL_MANAGEMENT_EVENTS"
  description = "GetSecretValue by an assumed role other than the ECS / bootstrap execution roles (incl. the break-glass task start)"
  event_pattern = jsonencode({
    source        = ["aws.secretsmanager"]
    "detail-type" = ["AWS API Call via CloudTrail"]
    detail = {
      eventName = ["GetSecretValue"]
      userIdentity = {
        sessionContext = {
          sessionIssuer = { userName = [{ "anything-but" = concat(values(module.platform.ecs_execution_role_names), [local.bootstrap_exec_role]) }] }
        }
      }
    }
  })
}

# The bootstrap task (master secret) started by anyone but its state machine: RunTask/StartTask of the
# bootstrap family by any other role, the root user or an IAM user. Silent on a normal deploy.
resource "aws_cloudwatch_event_rule" "bootstrap_run_outside_state_machine" {
  name        = "${local.name}-bootstrap-run-outside-state-machine"
  state       = "ENABLED_WITH_ALL_CLOUDTRAIL_MANAGEMENT_EVENTS"
  description = "bootstrap-migrate (RDS master secret) started by someone other than its Step Functions role"
  event_pattern = jsonencode({
    source        = ["aws.ecs"]
    "detail-type" = ["AWS API Call via CloudTrail"]
    detail = {
      eventName         = ["RunTask", "StartTask"]
      requestParameters = { taskDefinition = [{ wildcard = "*${local.bootstrap_family}*" }] }
      "$or" = [
        { userIdentity = { sessionContext = { sessionIssuer = { userName = [{ "anything-but" = local.bootstrap_sfn_role }] } } } },
        { userIdentity = { type = ["Root", "IAMUser"] } },
      ]
    }
  })
}

# What the bootstrap task or its state machine runs changed outside the deploy: a new revision of the
# family (incl. one that passes the bootstrap execution role), or the state machine edited/deleted.
# Fires on a Terraform apply that bumps the bootstrap image too: expected then, a reviewed change.
resource "aws_cloudwatch_event_rule" "bootstrap_definition_changed" {
  name        = "${local.name}-bootstrap-definition-changed"
  state       = "ENABLED_WITH_ALL_CLOUDTRAIL_MANAGEMENT_EVENTS"
  description = "New bootstrap-migrate task revision or a changed bootstrap state machine (expected only on a Terraform apply)"
  event_pattern = jsonencode({
    source        = ["aws.ecs", "aws.states"]
    "detail-type" = ["AWS API Call via CloudTrail"]
    detail = {
      "$or" = [
        { eventName = ["RegisterTaskDefinition"], requestParameters = { family = [local.bootstrap_family] } },
        { eventName = ["RegisterTaskDefinition"], requestParameters = { executionRoleArn = [{ wildcard = "*:role/${local.bootstrap_exec_role}" }] } },
        { eventName = ["UpdateStateMachine", "DeleteStateMachine"], requestParameters = { stateMachineArn = [{ wildcard = "*:stateMachine:${local.bootstrap_family}" }] } },
      ]
    }
  })
}

# T-0063: the migrator URL (role app_migrator = owner of every table, can switch RLS off) may be read ONLY by the
# bootstrap execution role. Any other reader — a service execution role (a deploy-registered revision that maps
# it), a human role, root or an IAM user — mails the Owner. Silent on a normal deploy. Matches the secret by name
# (CloudTrail requestParameters.secretId holds the ARN or the name the caller used).
resource "aws_cloudwatch_event_rule" "migrator_url_read" {
  name        = "${local.name}-migrator-url-read"
  state       = "ENABLED_WITH_ALL_CLOUDTRAIL_MANAGEMENT_EVENTS"
  description = "GetSecretValue of the app_migrator URL by anyone except the bootstrap execution role"
  event_pattern = jsonencode({
    source        = ["aws.secretsmanager"]
    "detail-type" = ["AWS API Call via CloudTrail"]
    detail = {
      eventName         = ["GetSecretValue"]
      requestParameters = { secretId = [{ wildcard = "*${module.platform.migrator_url_secret_name}*" }] }
      "$or" = [
        { userIdentity = { sessionContext = { sessionIssuer = { userName = [{ "anything-but" = local.bootstrap_exec_role }] } } } },
        { userIdentity = { type = ["Root", "IAMUser"] } },
      ]
    }
  })
}

# "anything-but" above never matches events WITHOUT a session issuer (root, IAM users with long-lived keys),
# so those get their own rule.
resource "aws_cloudwatch_event_rule" "secret_read_by_root_or_user" {
  name        = "${local.name}-secret-read-by-root-or-user"
  state       = "ENABLED_WITH_ALL_CLOUDTRAIL_MANAGEMENT_EVENTS"
  description = "GetSecretValue by the root user or an IAM user (should never happen)"
  event_pattern = jsonencode({
    source        = ["aws.secretsmanager"]
    "detail-type" = ["AWS API Call via CloudTrail"]
    detail = {
      eventName    = ["GetSecretValue"]
      userIdentity = { type = ["Root", "IAMUser"] }
    }
  })
}

resource "aws_cloudwatch_event_target" "break_glass" {
  for_each = {
    used        = aws_cloudwatch_event_rule.break_glass_used.name
    assumed     = aws_cloudwatch_event_rule.break_glass_assumed.name
    secret      = aws_cloudwatch_event_rule.secret_read_by_human.name
    secret_root = aws_cloudwatch_event_rule.secret_read_by_root_or_user.name
    bs_run      = aws_cloudwatch_event_rule.bootstrap_run_outside_state_machine.name
    bs_changed  = aws_cloudwatch_event_rule.bootstrap_definition_changed.name
    migrator    = aws_cloudwatch_event_rule.migrator_url_read.name
  }
  rule      = each.value
  target_id = "alerts"
  arn       = module.monitoring.alerts_topic_arn
}
