# Offline plan tests with MOCK AWS providers — no credentials, nothing created.
#   terraform init -backend=false && terraform test

mock_provider "aws" {
  mock_data "aws_iam_policy_document" {
    defaults = { json = "{\"Version\":\"2012-10-17\",\"Statement\":[]}" }
  }
  mock_data "aws_availability_zones" {
    defaults = { names = ["me-central-1a", "me-central-1b", "me-central-1c"] }
  }
  mock_data "aws_caller_identity" {
    defaults = { account_id = "000000000000" }
  }
  mock_data "aws_partition" {
    defaults = { partition = "aws" }
  }
}

mock_provider "aws" {
  alias = "us_east_1"
}

variables {
  aws_account_id = "000000000000"
  api_domain     = "api.staging.example.sa"
  web_domain     = "app.staging.example.sa"
}

run "plans_in_uae_by_default" {
  command = plan
  assert {
    condition     = var.aws_region == "me-central-1"
    error_message = "staging default region must be me-central-1"
  }
}

run "moves_to_ksa_with_one_parameter" {
  command = plan
  variables {
    aws_region       = "xx-ksa-1"
    ksa_region_codes = ["xx-ksa-1"]
  }
}

run "rejects_any_other_region" {
  command = plan
  variables {
    aws_region = "xx-other-1"
  }
  expect_failures = [var.aws_region]
}
