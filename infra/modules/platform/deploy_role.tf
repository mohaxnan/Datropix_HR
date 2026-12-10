# GitHub Actions deploy role via OIDC — no long-lived AWS keys anywhere (not in GitHub secrets either).
# Trust is limited to ONE repository and ONE GitHub environment ("staging" / "production"):
#   sub = repo:<owner>/<repo>:environment:<env>
# The production GitHub environment has the Owner as required reviewer, so a production deploy is a
# manual, approved step (T-0024). Permissions: push images, roll ECS services, upload the web bundle.

resource "aws_iam_openid_connect_provider" "github" {
  count          = var.create_github_oidc_provider ? 1 : 0
  url            = "https://token.actions.githubusercontent.com"
  client_id_list = ["sts.amazonaws.com"]
}

locals {
  github_oidc_provider_arn = var.create_github_oidc_provider ? aws_iam_openid_connect_provider.github[0].arn : "arn:${local.partition}:iam::${local.account_id}:oidc-provider/token.actions.githubusercontent.com"
}

data "aws_iam_policy_document" "deploy_assume" {
  statement {
    actions = ["sts:AssumeRoleWithWebIdentity"]
    principals {
      type        = "Federated"
      identifiers = [local.github_oidc_provider_arn]
    }
    condition {
      test     = "StringEquals"
      variable = "token.actions.githubusercontent.com:aud"
      values   = ["sts.amazonaws.com"]
    }
    condition {
      test     = "StringEquals"
      variable = "token.actions.githubusercontent.com:sub"
      values   = ["repo:${var.github_repository}:environment:${var.environment}"]
    }
  }
}

resource "aws_iam_role" "deploy" {
  name                 = "${var.name}-github-deploy"
  assume_role_policy   = data.aws_iam_policy_document.deploy_assume.json
  max_session_duration = 3600
}

data "aws_iam_policy_document" "deploy" {
  statement {
    sid       = "EcrAuth"
    actions   = ["ecr:GetAuthorizationToken"]
    resources = ["*"]
  }
  statement {
    sid = "EcrPush"
    actions = [
      "ecr:BatchCheckLayerAvailability", "ecr:BatchGetImage", "ecr:CompleteLayerUpload",
      "ecr:InitiateLayerUpload", "ecr:PutImage", "ecr:UploadLayerPart", "ecr:DescribeImages",
    ]
    resources = [for r in aws_ecr_repository.this : r.arn]
  }
  # T-0069: pull (read) the pinned bootstrap image from this environment's own repositories to read its
  # migration-set label. Pulling grants nothing to run: the deploy role still has no RunTask and no PassRole
  # on the bootstrap execution role.
  statement {
    sid       = "EcrPullOwnRepos"
    actions   = ["ecr:GetDownloadUrlForLayer"]
    resources = [for r in aws_ecr_repository.this : r.arn]
  }
  statement {
    sid       = "EcrKms"
    actions   = ["kms:Decrypt", "kms:GenerateDataKey"]
    resources = [aws_kms_key.data.arn]
    # Only through ECR: the GitHub-assumable role must not decrypt snapshots / files with this key.
    condition {
      test     = "StringEquals"
      variable = "kms:ViaService"
      values   = ["ecr.${local.region}.amazonaws.com"]
    }
  }
  statement {
    sid       = "EcsRead"
    actions   = ["ecs:DescribeTaskDefinition", "ecs:RegisterTaskDefinition", "ecs:DescribeServices"]
    resources = ["*"] # these actions do not support resource-level scoping
  }
  statement {
    sid       = "EcsRoll"
    actions   = ["ecs:UpdateService"]
    resources = [for k, s in aws_ecs_service.this : s.id if contains(local.deploy_services, k)]
  }
  # T-0063: only the api / worker execution + task roles (local.deploy_services). Never the bootstrap execution
  # role (G11), never another service's roles, never a wildcard (G13).
  statement {
    sid       = "PassApiWorkerRolesOnly"
    actions   = ["iam:PassRole"]
    resources = concat([for s in local.deploy_services : aws_iam_role.execution[s].arn], [for s in local.deploy_services : aws_iam_role.task[s].arn])
    condition {
      test     = "StringEquals"
      variable = "iam:PassedToService"
      values   = ["ecs-tasks.amazonaws.com"]
    }
  }
  # One-off bootstrap-migrate task (bootstrap.tf, review B1): the deploy role may only START the
  # Terraform-owned state machine that runs the pinned revision, and read that execution's status.
  # No ecs:RunTask and no PassRole on the bootstrap execution role here (guardrail G11).
  dynamic "statement" {
    for_each = local.bootstrap_enabled ? [1] : []
    content {
      sid       = "StartBootstrapStateMachineOnly"
      actions   = ["states:StartExecution"]
      resources = [aws_sfn_state_machine.bootstrap_migrate[0].arn]
    }
  }
  # T-0069 migration guard (infra/deploy/deploy.sh step 1b): READ the state machine definition to find the pinned
  # task-definition revision, so the deploy can compare the pinned image's migration set with the release's and
  # stop on a difference. Read-only: it cannot change the definition, the revision or the image (B1 kept).
  dynamic "statement" {
    for_each = local.bootstrap_enabled ? [1] : []
    content {
      sid       = "ReadBootstrapStateMachineDefinition"
      actions   = ["states:DescribeStateMachine"]
      resources = [aws_sfn_state_machine.bootstrap_migrate[0].arn]
    }
  }
  dynamic "statement" {
    for_each = local.bootstrap_enabled ? [1] : []
    content {
      sid       = "WatchBootstrapExecution"
      actions   = ["states:DescribeExecution"]
      resources = ["arn:${local.partition}:states:${local.region}:${local.account_id}:execution:${aws_sfn_state_machine.bootstrap_migrate[0].name}:*"]
    }
  }
  statement {
    sid       = "WebBundle"
    actions   = ["s3:ListBucket", "s3:PutObject", "s3:DeleteObject", "s3:GetObject"]
    resources = [aws_s3_bucket.web.arn, "${aws_s3_bucket.web.arn}/*"]
  }
  statement {
    sid       = "WebInvalidate"
    actions   = ["cloudfront:CreateInvalidation"]
    resources = [aws_cloudfront_distribution.web.arn]
  }
}

resource "aws_iam_role_policy" "deploy" {
  role   = aws_iam_role.deploy.id
  policy = data.aws_iam_policy_document.deploy.json
}
