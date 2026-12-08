# PRODUCTION inputs. No region default on purpose: the region must be a Saudi AWS region code that the
# Owner adds to ksa_region_codes once AWS publishes it (we do not guess the code). Guardrail G7 fails the
# build if this file names any non-KSA region.

variable "aws_region" {
  description = "AWS region for ALL production resources. Must be a Saudi Arabia region (listed in ksa_region_codes)."
  type        = string
  validation {
    condition     = contains(var.ksa_region_codes, var.aws_region)
    error_message = "Production must run in an AWS region located in Saudi Arabia (add its code to ksa_region_codes)."
  }
}

variable "ksa_region_codes" {
  description = "AWS region codes located in Saudi Arabia. Required, no default: set from AWS's official region list."
  type        = list(string)
  validation {
    condition     = length(var.ksa_region_codes) > 0
    error_message = "ksa_region_codes must list at least one Saudi AWS region code."
  }
}

variable "aws_account_id" {
  description = "The PRODUCTION AWS account ID (12 digits) — never the staging account."
  type        = string
  validation {
    condition     = can(regex("^[0-9]{12}$", var.aws_account_id))
    error_message = "aws_account_id must be 12 digits."
  }
}

variable "github_repository" {
  type    = string
  default = "mohaxnan/Datropix_HR"
}

variable "api_domain" {
  type = string
}

variable "web_domain" {
  type = string
}

variable "route53_zone_id" {
  type    = string
  default = null
}

variable "db_instance_class" {
  description = "Pilot size. Raise when load requires (reviewed PR)."
  type        = string
  default     = "db.t4g.medium"
}

variable "inject_database_url" {
  type    = bool
  default = false
}

variable "browser_runner_enabled" {
  description = "Run the browser-runner sidecar (ADR-0011). Off until the pilot connector ships (Phase 3)."
  type        = bool
  default     = false
}

variable "alert_emails" {
  description = "Who receives alerts (the Owner). Only in production.tfvars (gitignored)."
  type        = list(string)
  default     = []
}

variable "break_glass_principal_arns" {
  description = "IAM principals (the Owner's admin role from IAM Identity Center) allowed to assume the break-glass role, with MFA. Empty = nobody."
  type        = list(string)
  default     = []
}

variable "break_glass_psql_image" {
  description = "Client image for the break-glass psql task. Major version = the DB major. Pin by digest (@sha256:...) at first apply."
  type        = string
  default     = "public.ecr.aws/docker/library/postgres:17.6-alpine"
}

variable "files_bucket_data_events" {
  description = "CloudTrail S3 data events on the files bucket: who read/wrote which tenant document (PDPL access trail). Small cost at pilot volume; Owner may turn off."
  type        = bool
  default     = true
}

variable "audit_log_retention_days" {
  description = "Days CloudTrail log files are kept in the audit bucket."
  type        = number
  default     = 400
}
