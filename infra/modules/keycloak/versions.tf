# Keycloak runtime for a KSA environment (T-0103, ADR-0017 D6, CONSTRAINTS §4 v1.7). NOT APPLIED: written and
# checked offline (fmt / validate / terraform test with mock providers / guardrails). First apply follows the
# Phase 1 gate and the AWS account (Owner item #17), see README.md in this folder.
terraform {
  required_version = ">= 1.11" # write-only arguments (database.tf, secrets.tf)
  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 6.0"
    }
    # Ephemeral random_password only: generated on the operator machine, never stored in state or plan.
    random = {
      source  = "hashicorp/random"
      version = "~> 3.7"
    }
  }
}

data "aws_caller_identity" "current" {}
data "aws_region" "current" {}
data "aws_partition" "current" {}

locals {
  account_id = data.aws_caller_identity.current.account_id
  region     = data.aws_region.current.region
  partition  = data.aws_partition.current.partition
  kc         = "${var.name}-keycloak"
}
