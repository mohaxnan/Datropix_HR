# Keycloak (ADR-0017 D6, T-0103) in the production KSA environment. NOT APPLIED. Off by default
# (keycloak_enabled = false) so the existing production plan is unchanged; the first apply that turns it on follows
# the Phase 1 gate + AWS account (Owner item #17) and infra/modules/keycloak/README.md.
# Same region as everything else (var.aws_region, a KSA code): no provider alias, no cross-region copy.

variable "keycloak_enabled" {
  description = "Create the Keycloak runtime (module keycloak). Needs the keycloak_* values below."
  type        = bool
  default     = false
}

variable "keycloak_image" {
  description = "Keycloak image pinned by digest, version >= 26.8.2 (same rule as the module, checked here so the plan fails on this variable)."
  type        = string
  default     = null
  validation {
    condition = var.keycloak_image == null || (can(regex("^[a-z0-9.-]+(:[0-9]+)?/[a-z0-9._/-]+:[0-9]+\\.[0-9]+\\.[0-9]+@sha256:[0-9a-f]{64}$", coalesce(var.keycloak_image, "-"))) && try(
      tonumber(regex(":([0-9]+)\\.([0-9]+)\\.([0-9]+)@", var.keycloak_image)[0]) * 1000000 +
      tonumber(regex(":([0-9]+)\\.([0-9]+)\\.([0-9]+)@", var.keycloak_image)[1]) * 1000 +
      tonumber(regex(":([0-9]+)\\.([0-9]+)\\.([0-9]+)@", var.keycloak_image)[2]) >= 26008002,
      false,
    ))
    error_message = "keycloak_image must be <registry>/<repo>:X.Y.Z@sha256:<digest> with X.Y.Z >= 26.8.2."
  }
}

variable "keycloak_auth_domain" {
  description = "Public login host, e.g. auth.<domain>."
  type        = string
  default     = null
}

variable "keycloak_admin_domain" {
  description = "Admin console host (internal load balancer only)."
  type        = string
  default     = null
}

variable "keycloak_admin_route53_zone_id" {
  description = "Private hosted zone (associated with the VPC) for keycloak_admin_domain."
  type        = string
  default     = null
}

variable "keycloak_admin_allowed_cidrs" {
  description = "VPN / bastion ranges (RFC 1918 only) allowed to open the admin console."
  type        = list(string)
  default     = []
  validation {
    condition = alltrue([
      for c in var.keycloak_admin_allowed_cidrs : can(cidrhost(c, 0)) && can(regex("^(10\\.|192\\.168\\.|172\\.(1[6-9]|2[0-9]|3[01])\\.)", c))
    ])
    error_message = "keycloak_admin_allowed_cidrs: private RFC 1918 ranges only (the admin console is never on the internet)."
  }
}

variable "keycloak_db_instance_class" {
  type    = string
  default = "db.t4g.medium"
}

check "keycloak_inputs" {
  assert {
    condition = !var.keycloak_enabled || (
      var.keycloak_image != null && var.keycloak_auth_domain != null && var.keycloak_admin_domain != null &&
      length(var.keycloak_admin_allowed_cidrs) > 0
    )
    error_message = "keycloak_enabled needs keycloak_image, keycloak_auth_domain, keycloak_admin_domain and keycloak_admin_allowed_cidrs."
  }
}

# Public subnets of the platform VPC (modules/network tags them Tier = public).
data "aws_subnets" "keycloak_public" {
  count = var.keycloak_enabled ? 1 : 0
  filter {
    name   = "vpc-id"
    values = [module.platform.vpc_id]
  }
  tags = {
    Tier = "public"
  }
}

module "keycloak" {
  source = "../../modules/keycloak"
  count  = var.keycloak_enabled ? 1 : 0

  name        = local.name
  environment = "production"

  vpc_id                      = module.platform.vpc_id
  private_subnet_ids          = module.platform.private_subnet_ids
  public_subnet_ids           = data.aws_subnets.keycloak_public[0].ids
  ecs_cluster_name            = module.platform.ecs_cluster_name
  app_tasks_security_group_id = module.platform.tasks_security_group_id

  image         = var.keycloak_image
  desired_count = 2 # one per AZ (ADR-0017 D6: >= 2)

  auth_domain           = var.keycloak_auth_domain
  admin_domain          = var.keycloak_admin_domain
  route53_zone_id       = var.route53_zone_id
  admin_route53_zone_id = var.keycloak_admin_route53_zone_id
  admin_allowed_cidrs   = var.keycloak_admin_allowed_cidrs

  db_instance_class        = var.keycloak_db_instance_class
  db_backup_retention_days = 35

  alarm_topic_arn    = module.monitoring.alerts_topic_arn
  backup_plan_id     = module.monitoring.backup_plan_id
  logs_kms_key_arn   = module.platform.kms_logs_key_arn
  log_retention_days = 365
}

output "keycloak_public_lb_dns_name" {
  value = var.keycloak_enabled ? module.keycloak[0].public_lb_dns_name : null
}

output "keycloak_execution_role_name" {
  value = var.keycloak_enabled ? module.keycloak[0].execution_role_name : null
}

output "keycloak_dns_validation_records" {
  value = var.keycloak_enabled ? module.keycloak[0].dns_validation_records : null
}
