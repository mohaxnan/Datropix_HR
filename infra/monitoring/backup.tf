# Daily encrypted backups, two layers:
#   1. RDS automated backups (platform/database.tf): daily snapshot + WAL = point-in-time restore inside
#      db_backup_retention_days. Encrypted with the data key.
#   2. AWS Backup (this file): a daily recovery point at 01:00 Asia/Riyadh in a KMS-encrypted vault,
#      kept backup_daily_retention_days (+ monthly points in production). Deleted automatically after that.
#
# No copy_action and no second vault: every recovery point stays in the environment's own region
# (ADR-0004; guardrail G7 fails the build if a cross-region copy appears).

resource "aws_backup_vault" "this" {
  name        = "${var.name}-vault"
  kms_key_arn = var.kms_data_key_arn
}

# Governance-mode lock: a recovery point cannot be deleted before min_retention_days by anyone without
# the special backup:BypassGovernanceRetention right (production only).
resource "aws_backup_vault_lock_configuration" "this" {
  count              = var.backup_vault_lock ? 1 : 0
  backup_vault_name  = aws_backup_vault.this.name
  min_retention_days = 7
  max_retention_days = max(var.backup_daily_retention_days, var.backup_monthly_retention_days)
}

resource "aws_backup_plan" "this" {
  name = "${var.name}-plan"

  rule {
    rule_name         = "daily"
    target_vault_name = aws_backup_vault.this.name
    schedule          = "cron(0 22 * * ? *)" # 22:00 UTC = 01:00 Asia/Riyadh
    start_window      = 60
    completion_window = 360
    lifecycle {
      delete_after = var.backup_daily_retention_days
    }
  }

  dynamic "rule" {
    for_each = var.backup_monthly_retention_days > 0 ? [1] : []
    content {
      rule_name         = "monthly"
      target_vault_name = aws_backup_vault.this.name
      schedule          = "cron(0 23 L * ? *)" # last day 23:00 UTC = 1st of the month, 02:00 Asia/Riyadh
      start_window      = 60
      completion_window = 720
      lifecycle {
        delete_after = var.backup_monthly_retention_days
      }
    }
  }
}

data "aws_iam_policy_document" "backup_assume" {
  statement {
    actions = ["sts:AssumeRole"]
    principals {
      type        = "Service"
      identifiers = ["backup.amazonaws.com"]
    }
  }
}

resource "aws_iam_role" "backup" {
  name               = "${var.name}-backup"
  assume_role_policy = data.aws_iam_policy_document.backup_assume.json
}

locals {
  backup_managed_policies = concat(
    ["AWSBackupServiceRolePolicyForBackup", "AWSBackupServiceRolePolicyForRestores"],
    length(var.backup_s3_bucket_arns) > 0 ? ["AWSBackupServiceRolePolicyForS3Backup", "AWSBackupServiceRolePolicyForS3Restore"] : [],
  )
  # Guardrail G15 (T-0077): AWS managed policies are attached only by literal ARN from the guard's allow-list,
  # so the full ARN of each one is written out here (same ARNs as before, same for_each keys).
  backup_managed_policy_arns = {
    AWSBackupServiceRolePolicyForBackup    = "arn:${local.partition}:iam::aws:policy/service-role/AWSBackupServiceRolePolicyForBackup"
    AWSBackupServiceRolePolicyForRestores  = "arn:${local.partition}:iam::aws:policy/service-role/AWSBackupServiceRolePolicyForRestores"
    AWSBackupServiceRolePolicyForS3Backup  = "arn:${local.partition}:iam::aws:policy/AWSBackupServiceRolePolicyForS3Backup"
    AWSBackupServiceRolePolicyForS3Restore = "arn:${local.partition}:iam::aws:policy/AWSBackupServiceRolePolicyForS3Restore"
  }
}

resource "aws_iam_role_policy_attachment" "backup" {
  for_each   = toset(local.backup_managed_policies)
  role       = aws_iam_role.backup.name
  policy_arn = local.backup_managed_policy_arns[each.value]
}

# The data key is customer-managed: the backup role needs explicit use of it.
# No kms:ViaService condition yet: the only exception to guardrail G10 (by this sid), tracked as its own follow-up.
data "aws_iam_policy_document" "backup_kms" {
  statement {
    sid       = "BackupServiceDataKey"
    actions   = ["kms:Decrypt", "kms:Encrypt", "kms:GenerateDataKey*", "kms:ReEncrypt*", "kms:DescribeKey", "kms:CreateGrant"]
    resources = [var.kms_data_key_arn]
  }
}

resource "aws_iam_role_policy" "backup_kms" {
  role   = aws_iam_role.backup.id
  policy = data.aws_iam_policy_document.backup_kms.json
}

resource "aws_backup_selection" "this" {
  name         = "${var.name}-data"
  plan_id      = aws_backup_plan.this.id
  iam_role_arn = aws_iam_role.backup.arn
  resources    = concat([var.db_instance_arn], var.backup_s3_bucket_arns)
}

# ---------- Backup failures → alert ----------
resource "aws_cloudwatch_event_rule" "backup_failed" {
  name        = "${var.name}-backup-failed"
  description = "AWS Backup job failed, aborted or expired"
  event_pattern = jsonencode({
    source        = ["aws.backup"]
    "detail-type" = ["Backup Job State Change", "Restore Job State Change"]
    detail = {
      state = ["FAILED", "ABORTED", "EXPIRED"]
    }
  })
}

resource "aws_cloudwatch_event_target" "backup_failed" {
  rule      = aws_cloudwatch_event_rule.backup_failed.name
  target_id = "alerts"
  arn       = aws_sns_topic.alerts.arn
}
