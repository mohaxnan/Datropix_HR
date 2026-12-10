# PRODUCTION — real personal data (pilot company from Phase 3). AWS Saudi region ONLY (ADR-0004,
# CONSTRAINTS §4). Separate AWS account and separate KMS keys from staging. NEVER APPLIED YET:
# written and validated offline (T-0024); first apply follows the Owner checklist in the card.
#
# Region rule: every resource lives in var.aws_region, which must be listed in var.ksa_region_codes
# (no default: the AWS KSA region code is set by the Owner when AWS publishes it). Data never leaves it:
# no cross-region backup copy (guardrail G7), no replica elsewhere.
# The only non-KSA API use is the CloudFront TLS certificate in us-east-1 (AWS requires it there; it holds
# certificate metadata, no data) and global IAM.

terraform {
  required_version = ">= 1.11"
  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 6.0"
    }
  }
  backend "s3" {}
}

# T-0082: ARNs built in this root use the partition like modules/platform and monitoring (no literal "arn:aws:").
data "aws_partition" "current" {}

locals {
  name      = "dxhr-production"
  partition = data.aws_partition.current.partition
  tags = {
    Project            = "datropix-hr"
    Environment        = "production"
    DataClassification = "personal-data"
    ManagedBy          = "terraform"
  }
}

provider "aws" {
  region              = var.aws_region
  allowed_account_ids = [var.aws_account_id]
  default_tags {
    tags = local.tags
  }
}

provider "aws" {
  alias               = "us_east_1"
  region              = "us-east-1"
  allowed_account_ids = [var.aws_account_id]
  default_tags {
    tags = local.tags
  }
}

module "platform" {
  source = "../../modules/platform"
  providers = {
    aws           = aws
    aws.us_east_1 = aws.us_east_1
  }

  name                = local.name
  environment         = "production"
  synthetic_data_only = false
  github_repository   = var.github_repository

  api_domain      = var.api_domain
  web_domain      = var.web_domain
  route53_zone_id = var.route53_zone_id

  vpc_cidr   = "10.50.0.0/16" # different from staging (10.40/16) in case the two are ever peered
  az_count   = 2
  nat_per_az = true # an AZ outage must not cut the other AZ off

  db_instance_class        = var.db_instance_class
  db_allocated_storage_gb  = 50
  db_multi_az              = true
  db_backup_retention_days = 35
  db_deletion_protection   = true

  files_noncurrent_days = 30
  log_retention_days    = 365 # audit trail for a year
  inject_database_url   = var.inject_database_url

  bootstrap_migrate_image  = var.bootstrap_migrate_image
  db_role_password_version = var.db_role_password_version

  services = {
    api = {
      enabled       = true
      cpu           = 512
      memory        = 1024
      desired_count = 2 # one per AZ
      port          = 8080
      health_path   = "/health"
      files_access  = true
    }
    worker = {
      enabled       = true
      cpu           = 512
      memory        = 1024
      desired_count = 1
      port          = 0
      files_access  = true
    }
    # ADR-0011 sidecar for the pilot connector (Phase 3). No DB access, no files access, no secret storage.
    browser-runner = {
      enabled       = var.browser_runner_enabled
      cpu           = 1024
      memory        = 2048
      desired_count = 1
      port          = 3000
      files_access  = false
    }
  }
}

module "monitoring" {
  source = "../../monitoring"

  name                        = local.name
  alert_emails                = var.alert_emails
  ecs_cluster_name            = module.platform.ecs_cluster_name
  watched_services            = var.browser_runner_enabled ? ["api", "worker", "browser-runner"] : ["api", "worker"]
  alb_arn_suffix              = module.platform.alb_arn_suffix
  api_target_group_arn_suffix = module.platform.api_target_group_arn_suffix
  api_log_group_name          = module.platform.api_log_group_name
  db_instance_id              = module.platform.db_instance_id
  db_instance_arn             = module.platform.db_instance_arn
  kms_data_key_arn            = module.platform.kms_data_key_arn

  backup_daily_retention_days   = 35
  backup_monthly_retention_days = 365
  backup_s3_bucket_arns         = [module.platform.files_bucket_arn]
  backup_vault_lock             = true
  error_rate_percent            = 2
}
