# "No human has standing DB access" (T-0024):
#   - RDS is private (no public IP), reachable only from this environment's ECS tasks (security group).
#   - The RDS master password is generated and held by RDS in Secrets Manager; nobody knows it.
#   - The app connects as app_user / app_worker (no superuser, no BYPASSRLS).
#   - ECS exec is off (no shell into containers); no IAM users with keys; the deploy role cannot read secrets.
#
# Break-glass = the ONLY human path to the database, for an emergency or a restore:
#   assume role "<name>-break-glass" (MFA required, 1 h max) → read the master secret → connect through a
#   short-lived one-off ECS task (runbook in README.md). Every use is recorded by CloudTrail and sends an
#   alert to the Owner at once (EventBridge rules below). Nobody can assume it unless listed in
#   var.break_glass_principal_arns.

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

data "aws_iam_policy_document" "break_glass" {
  statement {
    sid       = "ReadDbMasterSecret"
    actions   = ["secretsmanager:GetSecretValue", "secretsmanager:DescribeSecret"]
    resources = [module.platform.db_master_secret_arn]
  }
  statement {
    sid       = "DecryptWithDataKey"
    actions   = ["kms:Decrypt"]
    resources = [module.platform.kms_data_key_arn]
  }
  statement {
    sid       = "Inspect"
    actions   = ["rds:Describe*", "ecs:Describe*", "ecs:List*", "logs:GetLogEvents", "logs:FilterLogEvents"]
    resources = ["*"]
  }
  statement {
    sid       = "RunOneOffTask"
    actions   = ["ecs:RunTask", "ecs:StopTask"]
    resources = ["*"]
    condition {
      test     = "ArnEquals"
      variable = "ecs:cluster"
      values   = ["arn:aws:ecs:${var.aws_region}:${var.aws_account_id}:cluster/${module.platform.ecs_cluster_name}"]
    }
  }
}

resource "aws_iam_role_policy" "break_glass" {
  role   = aws_iam_role.break_glass.id
  policy = data.aws_iam_policy_document.break_glass.json
}

# ---------- Alert on every use ----------
resource "aws_cloudwatch_event_rule" "break_glass_used" {
  name        = "${local.name}-break-glass-used"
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

# Any human (not the ECS execution role) reading an app or master DB secret.
resource "aws_cloudwatch_event_rule" "secret_read_by_human" {
  name        = "${local.name}-secret-read-by-human"
  description = "GetSecretValue by anything other than the ECS execution role"
  event_pattern = jsonencode({
    source        = ["aws.secretsmanager"]
    "detail-type" = ["AWS API Call via CloudTrail"]
    detail = {
      eventName = ["GetSecretValue"]
      userIdentity = {
        sessionContext = {
          sessionIssuer = { userName = [{ "anything-but" = "${local.name}-ecs-execution" }] }
        }
      }
    }
  })
}

resource "aws_cloudwatch_event_target" "break_glass" {
  for_each = {
    used    = aws_cloudwatch_event_rule.break_glass_used.name
    assumed = aws_cloudwatch_event_rule.break_glass_assumed.name
    secret  = aws_cloudwatch_event_rule.secret_read_by_human.name
  }
  rule      = each.value
  target_id = "alerts"
  arn       = module.monitoring.alerts_topic_arn
}
