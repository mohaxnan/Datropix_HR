variable "name" {
  description = "Name prefix for every resource, e.g. dxhr-staging."
  type        = string
  validation {
    condition     = can(regex("^[a-z][a-z0-9-]{2,20}$", var.name))
    error_message = "name: lowercase letters, digits and dashes, 3-21 chars."
  }
}

variable "environment" {
  description = "staging | production. Also passed to the containers as APP_ENV."
  type        = string
  validation {
    condition     = contains(["staging", "production"], var.environment)
    error_message = "environment must be staging or production."
  }
}

variable "synthetic_data_only" {
  description = "true = this environment may hold SYNTHETIC data only (staging). Adds an explicit IAM deny on connector secrets."
  type        = bool
}

variable "github_repository" {
  description = "owner/repo allowed to deploy via OIDC."
  type        = string
  default     = "mohaxnan/Datropix_HR"
}

variable "create_github_oidc_provider" {
  description = "Create the GitHub OIDC provider (once per AWS account). false if it already exists."
  type        = bool
  default     = true
}

variable "api_domain" {
  description = "Public host name of the API, e.g. api.staging.example.sa (placeholder until the Owner picks the domain)."
  type        = string
}

variable "web_domain" {
  description = "Public host name of the web app, e.g. app.staging.example.sa."
  type        = string
}

variable "route53_zone_id" {
  description = "Route 53 hosted zone for the domain. null = DNS is elsewhere; add the records from the outputs by hand."
  type        = string
  default     = null
}

# ---- network ----
variable "vpc_cidr" {
  type    = string
  default = "10.40.0.0/16"
}

variable "az_count" {
  type    = number
  default = 2
}

variable "nat_per_az" {
  type    = bool
  default = false
}

# ---- database ----
variable "db_engine_version" {
  description = "RDS PostgreSQL version — keep in step with infra/docker and CI (17.6)."
  type        = string
  default     = "17.6"
}

variable "db_instance_class" {
  type    = string
  default = "db.t4g.micro"
}

variable "db_allocated_storage_gb" {
  type    = number
  default = 20
}

variable "db_multi_az" {
  type    = bool
  default = false
}

variable "db_backup_retention_days" {
  description = "RDS automated backup / point-in-time-restore window (1-35 days)."
  type        = number
  default     = 7
  validation {
    condition     = var.db_backup_retention_days >= 1 && var.db_backup_retention_days <= 35
    error_message = "RDS allows 1-35 days; 0 (no backups) is never allowed here."
  }
}

variable "db_deletion_protection" {
  type    = bool
  default = true
}

# ---- files ----
variable "files_noncurrent_days" {
  description = "Days an overwritten/deleted file version is kept before it is destroyed."
  type        = number
  default     = 30
}

# ---- containers ----
variable "services" {
  description = "ECS services. Keys are also ECR repo names. 'api' is required (behind the ALB)."
  type = map(object({
    enabled       = bool
    cpu           = number
    memory        = number
    desired_count = number
    port          = number # 0 = no listening port
    health_path   = optional(string, "/health")
    files_access  = optional(bool, false)
  }))
  validation {
    condition     = contains(keys(var.services), "api") && var.services["api"].port > 0
    error_message = "services must contain 'api' with a port."
  }
}

variable "image_tag" {
  description = "Image tag used by the FIRST task definition. Later releases are rolled by infra/deploy/deploy.sh."
  type        = string
  default     = "bootstrap"
}

variable "inject_database_url" {
  description = "Inject DATABASE_URL from Secrets Manager into api/worker. Turn on only after the secret has a value (ECS refuses to start a task with an empty secret)."
  type        = bool
  default     = false
}

# ---- one-off DB bootstrap + migration task (bootstrap.tf, T-0049) ----
variable "bootstrap_migrate_image" {
  description = "Full image reference for the bootstrap-migrate task (built by T-0052; contract in card T-0049). null = task not created yet."
  type        = string
  default     = null
  validation {
    # Digest only, every environment (PR #124 B1): the deploy role can push to this repository, so a tag pin would
    # let it decide which image runs with the migrator secret. A digest names exactly the reviewed image.
    condition     = var.bootstrap_migrate_image == null || can(regex("^[a-z0-9.-]+(:[0-9]+)?/[a-z0-9._/-]+@sha256:[0-9a-f]{64}$", var.bootstrap_migrate_image))
    error_message = "bootstrap_migrate_image must be pinned by digest: registry/repo@sha256:<64 hex> (no tag)."
  }
}

variable "bootstrap_migrate_entrypoint" {
  description = "Absolute path of the bootstrap-migrate binary in the image; set as the task's entryPoint (no arguments). Contract: issue 2026-12-09_0300."
  type        = string
  default     = "/usr/local/bin/bootstrap-migrate"
  validation {
    condition     = can(regex("^/[A-Za-z0-9._/-]+$", var.bootstrap_migrate_entrypoint))
    error_message = "bootstrap_migrate_entrypoint must be one absolute path (no shell, no arguments)."
  }
}

variable "db_role_password_version" {
  description = "Bump to generate and write NEW app role passwords + URLs (write-only, never in state). Then run bootstrap-migrate and roll the services."
  type        = number
  default     = 1
}

variable "log_level" {
  type    = string
  default = "info"
}

variable "log_retention_days" {
  type    = number
  default = 30
}
