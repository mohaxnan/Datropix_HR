variable "name" {
  description = "Environment name prefix, e.g. dxhr-production. Keycloak resources are named <name>-keycloak*."
  type        = string
}

variable "environment" {
  description = "production or staging (staging = synthetic data only, AWS UAE allowed by ADR-0004)."
  type        = string
  validation {
    condition     = contains(["production", "staging"], var.environment)
    error_message = "environment must be production or staging."
  }
}

# ---------- Network (from modules/platform) ----------
variable "vpc_id" {
  type = string
}

variable "private_subnet_ids" {
  description = "Keycloak tasks, its database and the INTERNAL admin load balancer live here (>= 2 AZs)."
  type        = list(string)
  validation {
    condition     = length(var.private_subnet_ids) >= 2
    error_message = "at least 2 private subnets (2 AZs): ADR-0017 D6 needs >= 2 instances in different AZs."
  }
}

variable "public_subnet_ids" {
  description = "Only the PUBLIC login load balancer lives here."
  type        = list(string)
  validation {
    condition     = length(var.public_subnet_ids) >= 2
    error_message = "at least 2 public subnets (an ALB needs 2 AZs)."
  }
}

variable "ecs_cluster_name" {
  description = "Cluster of the environment (modules/platform output ecs_cluster_name)."
  type        = string
}

variable "app_tasks_security_group_id" {
  description = "Security group of the app tasks (modules/platform output tasks_security_group_id). The worker's event-feed job reaches the admin API through the internal admin load balancer from here."
  type        = string
}

# ---------- Image + size ----------
variable "image" {
  description = "Keycloak image pinned by digest: <registry>/<repo>:<major>.<minor>.<patch>@sha256:<64 hex>, version >= 26.8.2 (ADR-0017 D1). Recommended: an ECR pull-through copy of quay.io/keycloak/keycloak in the same region."
  type        = string
  validation {
    condition = can(regex("^[a-z0-9.-]+(:[0-9]+)?/[a-z0-9._/-]+:[0-9]+\\.[0-9]+\\.[0-9]+@sha256:[0-9a-f]{64}$", var.image)) && try(
      tonumber(regex(":([0-9]+)\\.([0-9]+)\\.([0-9]+)@", var.image)[0]) * 1000000 +
      tonumber(regex(":([0-9]+)\\.([0-9]+)\\.([0-9]+)@", var.image)[1]) * 1000 +
      tonumber(regex(":([0-9]+)\\.([0-9]+)\\.([0-9]+)@", var.image)[2]) >= 26008002,
      false,
    )
    error_message = "image must be <registry>/<repo>:X.Y.Z@sha256:<digest> with X.Y.Z >= 26.8.2 (exact patch, pinned by digest)."
  }
}

variable "desired_count" {
  description = "Keycloak instances (ADR-0017 D6: >= 2, spread over the AZs by Fargate)."
  type        = number
  default     = 2
  validation {
    condition     = var.desired_count >= 2
    error_message = "Keycloak needs >= 2 instances (ADR-0017 D6)."
  }
}

variable "cpu" {
  type    = number
  default = 1024
}

variable "memory" {
  type    = number
  default = 2048
}

# ---------- Host names ----------
variable "auth_domain" {
  description = "Public login host name, e.g. auth.example.sa (only /realms/* and /resources/* are forwarded)."
  type        = string
}

variable "admin_domain" {
  description = "Admin console host name, e.g. kc-admin.internal.example.sa. Served ONLY by the internal load balancer."
  type        = string
}

variable "route53_zone_id" {
  description = "Public hosted zone for auth_domain + certificate validation. null = add the records at the DNS provider by hand."
  type        = string
  default     = null
}

variable "admin_route53_zone_id" {
  description = "PRIVATE hosted zone (associated with the VPC) for admin_domain. null = no record (operator adds one)."
  type        = string
  default     = null
}

variable "admin_allowed_cidrs" {
  description = "Private CIDRs (VPN / bastion range) that may open the admin console. RFC 1918 only: the admin host is never on the internet."
  type        = list(string)
  validation {
    condition = length(var.admin_allowed_cidrs) > 0 && alltrue([
      for c in var.admin_allowed_cidrs : can(cidrhost(c, 0)) && can(regex("^(10\\.|192\\.168\\.|172\\.(1[6-9]|2[0-9]|3[01])\\.)", c))
    ])
    error_message = "admin_allowed_cidrs: at least one, and only private RFC 1918 ranges (10/8, 172.16/12, 192.168/16)."
  }
}

# ---------- Database ----------
variable "db_engine_version" {
  type    = string
  default = "17.6"
}

variable "db_instance_class" {
  type    = string
  default = "db.t4g.medium"
}

variable "db_allocated_storage_gb" {
  type    = number
  default = 20
}

variable "db_backup_retention_days" {
  description = "RDS point-in-time window (encrypted automated backups, same region)."
  type        = number
  default     = 35
  validation {
    condition     = var.db_backup_retention_days >= 7 && var.db_backup_retention_days <= 35
    error_message = "db_backup_retention_days must be 7..35."
  }
}

variable "db_password_version" {
  description = "Bump to rotate the Keycloak DB password (write-only; then roll the Keycloak service)."
  type        = number
  default     = 1
}

variable "bootstrap_admin_enabled" {
  description = "Inject the temporary master-realm admin (first start only). Set false once a named admin with MFA exists (ADR-0017 D6); the secret stays for audit until deleted."
  type        = bool
  default     = true
}

variable "bootstrap_admin_password_version" {
  type    = number
  default = 1
}

# ---------- Edge rate limit (R4) ----------
variable "login_rate_limit" {
  description = "Max requests per source IP to the login endpoints per login_rate_window_sec; above it WAF blocks that IP for the window."
  type        = number
  default     = 100
  validation {
    condition     = var.login_rate_limit >= 10
    error_message = "WAF rate limits start at 10."
  }
}

variable "login_rate_window_sec" {
  type    = number
  default = 300
  validation {
    condition     = contains([60, 120, 300, 600], var.login_rate_window_sec)
    error_message = "WAF evaluation window must be 60, 120, 300 or 600 s."
  }
}

variable "global_rate_limit" {
  description = "Max requests per source IP to the whole public Keycloak host per login_rate_window_sec."
  type        = number
  default     = 2000
}

# ---------- Events (event-feed job) ----------
variable "events_retention_seconds" {
  description = "Login + admin event retention to set in every tenant realm (eventsExpiration / adminEventsExpiration). Must cover the event-feed poll (60 s) plus a replay window after an outage."
  type        = number
  default     = 604800
  validation {
    condition     = var.events_retention_seconds >= 86400
    error_message = "events must be kept >= 1 day so the event-feed job can replay after an outage."
  }
}

# ---------- Monitoring / backup / logs ----------
variable "alarm_topic_arn" {
  description = "Encrypted SNS topic for alarms (monitoring output alerts_topic_arn)."
  type        = string
}

variable "backup_plan_id" {
  description = "AWS Backup plan of the environment (monitoring output backup_plan_id): the Keycloak DB joins it."
  type        = string
}

variable "logs_kms_key_arn" {
  description = "KMS key for CloudWatch log groups (platform output kms_logs_key_arn)."
  type        = string
  nullable    = false
}

variable "log_retention_days" {
  type    = number
  default = 365
}
