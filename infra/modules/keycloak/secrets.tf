# Keycloak secrets (Secrets Manager, Keycloak's own KMS key). Values come from EPHEMERAL generated passwords through
# write-only arguments: no value is ever in git, tfvars, a plan or state (same pattern as modules/platform
# bootstrap.tf). Only the Keycloak execution role reads them (ecs.tf); ECS injects them as container secrets.
#
#   <name>/keycloak/db                 password of the RDS user `keycloak` (Keycloak's own database, not the app's)
#   <name>/keycloak/bootstrap-admin    temporary master-realm admin, first start only (bootstrap_admin_enabled)
#   <name>/keycloak/event-feed-client  client secret of the per-realm event-feed service account (value set when
#                                      the realm baseline creates the client; read by the worker — follow-up issue)

ephemeral "random_password" "keycloak" {
  for_each = toset(["db", "bootstrap-admin"])
  length   = 40
  special  = false # 40 alphanumerics ≈ 238 bits; safe in JDBC / env values without escaping
}

resource "aws_secretsmanager_secret" "keycloak" {
  for_each                = toset(["db", "bootstrap-admin", "event-feed-client"])
  name                    = "${var.name}/keycloak/${each.key}"
  description             = "Keycloak ${each.key} (T-0103). Read only by ${local.kc}-ecs-exec."
  kms_key_id              = aws_kms_key.keycloak.arn
  recovery_window_in_days = var.environment == "production" ? 30 : 7
}

resource "aws_secretsmanager_secret_version" "keycloak_db" {
  secret_id                = aws_secretsmanager_secret.keycloak["db"].id
  secret_string_wo         = ephemeral.random_password.keycloak["db"].result
  secret_string_wo_version = var.db_password_version
}

resource "aws_secretsmanager_secret_version" "keycloak_admin" {
  secret_id                = aws_secretsmanager_secret.keycloak["bootstrap-admin"].id
  secret_string_wo         = ephemeral.random_password.keycloak["bootstrap-admin"].result
  secret_string_wo_version = var.bootstrap_admin_password_version
}
