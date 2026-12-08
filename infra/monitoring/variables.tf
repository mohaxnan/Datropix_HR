variable "name" {
  description = "Name prefix of the environment, e.g. dxhr-staging."
  type        = string
}

variable "alert_emails" {
  description = "E-mail addresses that receive alerts (the Owner). Set in the gitignored *.tfvars only — never commit an address. Each address must confirm the AWS subscription e-mail once."
  type        = list(string)
  default     = []
}

# ---- what to watch (from the platform module outputs) ----
variable "ecs_cluster_name" {
  type = string
}

variable "watched_services" {
  description = "ECS services that must always have at least one running task."
  type        = list(string)
  default     = ["api", "worker"]
}

variable "alb_arn_suffix" {
  type = string
}

variable "api_target_group_arn_suffix" {
  type = string
}

variable "api_log_group_name" {
  type = string
}

variable "db_instance_id" {
  type = string
}

variable "db_instance_arn" {
  type = string
}

variable "kms_data_key_arn" {
  description = "The environment's data key: encrypts the backup vault (and is the RDS snapshot key)."
  type        = string
}

# ---- thresholds ----
variable "error_rate_percent" {
  description = "Alert when more than this % of API requests return 5xx over 5 minutes (min 20 requests)."
  type        = number
  default     = 5
}

variable "error_log_threshold" {
  description = "Alert when the API writes more than this many ERROR log lines in 5 minutes."
  type        = number
  default     = 10
}

variable "db_free_storage_min_gib" {
  description = "Alert when RDS free storage drops below this many GiB."
  type        = number
  default     = 2
}

# ---- backups ----
variable "backup_daily_retention_days" {
  description = "Days a daily AWS Backup recovery point is kept. Older points are deleted (PDPL: no keeping forever)."
  type        = number
  default     = 14
  validation {
    condition     = var.backup_daily_retention_days >= 7 && var.backup_daily_retention_days <= 35
    error_message = "Daily backups are kept 7-35 days."
  }
}

variable "backup_monthly_retention_days" {
  description = "Days a monthly recovery point is kept. 0 = no monthly backups (staging)."
  type        = number
  default     = 0
}

variable "backup_s3_bucket_arns" {
  description = "S3 buckets (versioned) to include in the AWS Backup plan. Production: the files bucket."
  type        = list(string)
  default     = []
}

variable "backup_vault_lock" {
  description = "Vault lock (governance mode): nobody can delete a recovery point before min retention. Production: true."
  type        = bool
  default     = false
}
