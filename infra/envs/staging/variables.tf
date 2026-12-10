variable "aws_region" {
  description = "Region for ALL staging resources. me-central-1 (UAE) until AWS KSA is live, then the KSA region code."
  type        = string
  default     = "me-central-1"
  validation {
    # Staging may run in the UAE (synthetic data) or in KSA. Never anywhere else.
    condition     = var.aws_region == "me-central-1" || contains(var.ksa_region_codes, var.aws_region)
    error_message = "Staging must run in me-central-1 (UAE, synthetic only) or an AWS KSA region listed in ksa_region_codes."
  }
}

variable "ksa_region_codes" {
  description = "AWS region codes located in Saudi Arabia. Empty until AWS publishes the KSA region; the Owner adds the code then."
  type        = list(string)
  default     = []
}

variable "aws_account_id" {
  description = "The STAGING AWS account ID (12 digits). Terraform refuses to run against any other account."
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

variable "db_multi_az" {
  description = "Staging default false (cost). true to rehearse a Multi-AZ failover."
  type        = bool
  default     = false
}

variable "alert_emails" {
  description = "Who receives alerts (the Owner). Only in staging.tfvars (gitignored) — never in git. At least one address (as in production)."
  type        = list(string)
  # No default: an apply without tfvars must not create an alert topic that alerts nobody (T-0016 review F8).
  validation {
    condition     = length(var.alert_emails) > 0 && alltrue([for e in var.alert_emails : can(regex("^[^@[:space:]]+@[^@[:space:]]+\\.[^@[:space:]]+$", e))])
    error_message = "alert_emails must hold at least one e-mail address (the Owner)."
  }
}

variable "inject_database_url" {
  type    = bool
  default = false
}

variable "bootstrap_migrate_image" {
  description = "Image of the one-off bootstrap-migrate task (T-0052 build), pinned by digest only (PR #124 B1). null = task not created yet."
  type        = string
  default     = null
  validation {
    # Digest only, like production: the deploy role can push to the bootstrap-migrate repository, so a tag is not a pin.
    condition     = var.bootstrap_migrate_image == null || can(regex("^[a-z0-9.-]+(:[0-9]+)?/[a-z0-9._/-]+@sha256:[0-9a-f]{64}$", var.bootstrap_migrate_image))
    error_message = "Staging bootstrap_migrate_image must be pinned by digest: registry/repo@sha256:<64 hex> (no tag)."
  }
}

variable "db_role_password_version" {
  description = "Bump to rotate the app DB role passwords (see infra/README.md step 7)."
  type        = number
  default     = 1
}
