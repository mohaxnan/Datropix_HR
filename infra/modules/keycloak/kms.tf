# Keycloak's OWN customer-managed key (ADR-0017 D6 "own database, own KMS key"): its RDS storage, automated
# backups/snapshots and its Secrets Manager secrets. Never shared with the app data key. (Log groups use the
# environment's logs key, platform output kms_logs_key_arn, whose policy already admits CloudWatch Logs.)

data "aws_iam_policy_document" "keycloak_key" {
  statement {
    sid       = "AccountAdmin"
    actions   = ["kms:*"]
    resources = ["*"]
    principals {
      type        = "AWS"
      identifiers = ["arn:${local.partition}:iam::${local.account_id}:root"]
    }
  }
}

resource "aws_kms_key" "keycloak" {
  description             = "${local.kc} data at rest (Keycloak RDS + backups, Keycloak secrets)"
  enable_key_rotation     = true
  deletion_window_in_days = 30
  policy                  = data.aws_iam_policy_document.keycloak_key.json
}

resource "aws_kms_alias" "keycloak" {
  name          = "alias/${local.kc}"
  target_key_id = aws_kms_key.keycloak.key_id
}
