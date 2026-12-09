terraform {
  required_version = ">= 1.11" # write-only arguments (bootstrap.tf)
  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 6.0"
      # aws.us_east_1 is used ONLY for the CloudFront TLS certificate of the static web bundle
      # (CloudFront requires its certificate in us-east-1). It holds no data.
      configuration_aliases = [aws.us_east_1]
    }
    # Ephemeral random_password only (bootstrap.tf): generated locally, never stored in state.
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
}
