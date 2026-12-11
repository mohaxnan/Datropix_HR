# Encrypted KSA backups (PDPL Phase 1): besides RDS automated backups (database.tf, PITR), the Keycloak DB joins the
# environment's AWS Backup plan (daily + monthly into the locked, KMS-encrypted vault of the monitoring module).
# Same region only (guardrail G7). Own backup role, because the Keycloak DB uses its own KMS key.

data "aws_iam_policy_document" "backup_assume" {
  statement {
    actions = ["sts:AssumeRole"]
    principals {
      type        = "Service"
      identifiers = ["backup.amazonaws.com"]
    }
    condition {
      test     = "StringEquals"
      variable = "aws:SourceAccount"
      values   = [local.account_id]
    }
  }
}

resource "aws_iam_role" "backup" {
  name               = "${local.kc}-backup"
  assume_role_policy = data.aws_iam_policy_document.backup_assume.json
}

resource "aws_iam_role_policy_attachment" "backup" {
  role       = aws_iam_role.backup.name
  policy_arn = "arn:${local.partition}:iam::aws:policy/service-role/AWSBackupServiceRolePolicyForBackup"
}

resource "aws_iam_role_policy_attachment" "restore" {
  role       = aws_iam_role.backup.name
  policy_arn = "arn:${local.partition}:iam::aws:policy/service-role/AWSBackupServiceRolePolicyForRestores"
}

# Use of the Keycloak key only through RDS / AWS Backup (G10: positive kms:ViaService), grants only for AWS resources.
data "aws_iam_policy_document" "backup_kms" {
  statement {
    sid       = "KeycloakKeyViaRdsAndBackup"
    actions   = ["kms:Decrypt", "kms:Encrypt", "kms:GenerateDataKey*", "kms:ReEncrypt*", "kms:DescribeKey"]
    resources = [aws_kms_key.keycloak.arn]
    condition {
      test     = "StringEquals"
      variable = "kms:ViaService"
      values   = ["rds.${local.region}.amazonaws.com", "backup.${local.region}.amazonaws.com"]
    }
  }
  statement {
    sid       = "KeycloakKeyGrantsForAwsResources"
    actions   = ["kms:CreateGrant"]
    resources = [aws_kms_key.keycloak.arn]
    condition {
      test     = "Bool"
      variable = "kms:GrantIsForAWSResource"
      values   = ["true"]
    }
    condition {
      test     = "StringEquals"
      variable = "kms:ViaService"
      values   = ["rds.${local.region}.amazonaws.com", "backup.${local.region}.amazonaws.com"]
    }
  }
}

resource "aws_iam_role_policy" "backup_kms" {
  role   = aws_iam_role.backup.id
  policy = data.aws_iam_policy_document.backup_kms.json
}

resource "aws_backup_selection" "keycloak" {
  name         = "${local.kc}-db"
  plan_id      = var.backup_plan_id
  iam_role_arn = aws_iam_role.backup.arn
  resources    = [aws_db_instance.keycloak.arn]
}
