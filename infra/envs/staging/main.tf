# STAGING — SYNTHETIC DATA ONLY (CONSTRAINTS §4 exception, ADR-0004 decision 3).
#
# Region rule: every resource of this environment lives in var.aws_region. Today that is AWS UAE
# (me-central-1) because the AWS Saudi region is not live with all required services. Moving staging
# to KSA = change `aws_region` in staging.tfvars (one parameter) — see infra/README.md "Move to KSA".
#
# Nothing here may ever hold real personal data or a real connector secret.

terraform {
  required_version = ">= 1.10"
  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 6.0"
    }
  }
  # Remote state: S3 bucket in the SAME region, native lock file. Values in backend.hcl (no secrets):
  #   terraform init -backend-config=backend.hcl
  backend "s3" {}
}

provider "aws" {
  region              = var.aws_region
  allowed_account_ids = [var.aws_account_id]
  default_tags {
    tags = {
      Project            = "datropix-hr"
      Environment        = "staging"
      DataClassification = "synthetic-only"
      ManagedBy          = "terraform"
    }
  }
}

# CloudFront certificates must live in us-east-1. Certificate metadata only — no data.
provider "aws" {
  alias               = "us_east_1"
  region              = "us-east-1"
  allowed_account_ids = [var.aws_account_id]
  default_tags {
    tags = {
      Project            = "datropix-hr"
      Environment        = "staging"
      DataClassification = "synthetic-only"
      ManagedBy          = "terraform"
    }
  }
}

module "platform" {
  source = "../../modules/platform"
  providers = {
    aws           = aws
    aws.us_east_1 = aws.us_east_1
  }

  name                = "dxhr-staging"
  environment         = "staging"
  synthetic_data_only = true
  github_repository   = var.github_repository

  api_domain      = var.api_domain
  web_domain      = var.web_domain
  route53_zone_id = var.route53_zone_id

  vpc_cidr   = "10.40.0.0/16"
  az_count   = 2
  nat_per_az = false

  db_instance_class        = "db.t4g.micro"
  db_multi_az              = var.db_multi_az
  db_backup_retention_days = 7
  db_deletion_protection   = false

  files_noncurrent_days = 7
  log_retention_days    = 30
  inject_database_url   = var.inject_database_url

  services = {
    api = {
      enabled       = true
      cpu           = 256
      memory        = 512
      desired_count = 1
      port          = 8080
      health_path   = "/health"
      files_access  = true
    }
    worker = {
      enabled       = true
      cpu           = 256
      memory        = 512
      desired_count = 1
      port          = 0
      files_access  = true
    }
    # No connectors in staging (no real connector secrets allowed) → browser-runner stays off.
    browser-runner = {
      enabled       = false
      cpu           = 512
      memory        = 1024
      desired_count = 0
      port          = 3000
    }
  }
}
