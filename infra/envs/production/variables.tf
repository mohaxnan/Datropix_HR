# PRODUCTION inputs. No region default on purpose: the region must be a Saudi AWS region code that the
# Owner adds to ksa_region_codes once AWS publishes it (we do not guess the code). Guardrail G7 fails the
# build if this file names any non-KSA region.
#
# The operator-supplied list alone is NOT trusted (one wrong line in a gitignored tfvars must not plan
# production in the UAE/EU): the second validation below is a hard, committed deny-list of EVERY AWS region
# code that exists today — none of them is in Saudi Arabia (UAE me-central-1 and Bahrain me-south-1 included).
# It is written as one anchored regex over full codes (no bare prefixes: the future KSA code is unknown).
# When AWS publishes the KSA code, replace both checks with `var.aws_region == "<ksa-code>"` (reviewed PR,
# claude-security), and add any region AWS opens elsewhere in the meantime to the deny-list.
locals {
  # Every public, GovCloud, China and EU-sovereign AWS region code known on 2026-12-09.
  non_ksa_region_regex = "^(us-(east|west)-[1-2]|us-gov-(east|west)-1|ca-(central|west)-1|mx-central-1|sa-east-1|eu-(central|west|south|north)-[1-3]|eusc-de-east-1|il-central-1|me-(central|south)-1|af-south-1|ap-(east|south|southeast|northeast)-[1-9]|cn-(north|northwest)-1)$"
}

variable "aws_region" {
  description = "AWS region for ALL production resources. Must be a Saudi Arabia region (listed in ksa_region_codes)."
  type        = string
  validation {
    condition     = contains(var.ksa_region_codes, var.aws_region)
    error_message = "Production must run in an AWS region located in Saudi Arabia (add its code to ksa_region_codes)."
  }
  validation {
    condition     = !can(regex(local.non_ksa_region_regex, var.aws_region))
    error_message = "This AWS region is NOT in Saudi Arabia (it is on the committed deny-list of existing non-KSA regions, UAE and Bahrain included). Production data must stay in KSA (CONSTRAINTS §4, ADR-0004)."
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
  description = "Who receives alerts (the Owner). Only in production.tfvars (gitignored). Required: at least one address."
  type        = list(string)
  validation {
    condition     = length(var.alert_emails) > 0 && alltrue([for e in var.alert_emails : can(regex("^[^@[:space:]]+@[^@[:space:]]+\\.[^@[:space:]]+$", e))])
    error_message = "Production needs at least one valid alert e-mail address (alarms that reach nobody are useless)."
  }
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

variable "bootstrap_migrate_image" {
  description = "Image of the one-off bootstrap-migrate task (T-0052 build). Production: pinned by digest. null = task not created yet."
  type        = string
  default     = null
  validation {
    condition     = var.bootstrap_migrate_image == null || can(regex("^[a-z0-9.-]+(:[0-9]+)?/[a-z0-9._/-]+@sha256:[0-9a-f]{64}$", var.bootstrap_migrate_image))
    error_message = "Production bootstrap_migrate_image must be pinned by digest: registry/repo@sha256:<64 hex>."
  }
}

variable "db_role_password_version" {
  description = "Bump to rotate the app DB role passwords (see infra/README.md step 7)."
  type        = number
  default     = 1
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
