# Secrets Manager: containers only. Terraform creates the secret names here. The three DB URLs (and the
# db/role-passwords secret) get their values in bootstrap.tf from EPHEMERAL generated passwords through
# write-only arguments (T-0049) — so no secret value ever appears in git, in tfvars, in a plan or in state.
#
# Naming: <env-name>/<area>/<secret>
#   <env>/app/database-url           api runtime DB URL — role app_user (RLS-bound, not superuser)
#   <env>/app/worker-database-url    worker runtime DB URL — role app_worker
#   <env>/app/migrator-database-url  URL of app_migrator (owns the schema, still not superuser). Readable ONLY by
#                                    <env>-bootstrap-exec (T-0063, guardrail G13; production alert migrator_url_read)
#   Each service has its own execution role that reads only its own URL (ecs.tf).
#   Roles come from backend/crates/db/bootstrap/roles.sql (ADR-0002 A1.2).
#   <env>/connectors/*            connector secrets (HR system, ClickUp, Drive) — PRODUCTION ONLY.
#                                 In a synthetic-data environment they are forbidden: an explicit IAM deny
#                                 is attached to every task role (see ecs.tf) and the guardrail check fails
#                                 the build if one is declared (infra/scripts/check-guardrails.sh).

locals {
  app_secrets = {
    "app/database-url"          = "Runtime DB URL for the api (role app_user: RLS-bound, not superuser, not BYPASSRLS)"
    "app/worker-database-url"   = "Runtime DB URL for the worker (role app_worker)"
    "app/migrator-database-url" = "DB URL for the migration task only (role app_migrator)"
  }
}

resource "aws_secretsmanager_secret" "app" {
  for_each                = local.app_secrets
  name                    = "${var.name}/${each.key}"
  description             = each.value
  kms_key_id              = aws_kms_key.data.arn
  recovery_window_in_days = var.environment == "production" ? 30 : 7
}
