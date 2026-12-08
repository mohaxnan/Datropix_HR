# Offline plan tests with MOCK AWS providers — no credentials, nothing created.
#   terraform init -backend=false && terraform test
# "xx-ksa-1" is a stand-in KSA code (the real one is set by the Owner).

mock_provider "aws" {
  mock_data "aws_iam_policy_document" {
    defaults = { json = "{\"Version\":\"2012-10-17\",\"Statement\":[]}" }
  }
  mock_data "aws_availability_zones" {
    defaults = { names = ["xx-ksa-1a", "xx-ksa-1b", "xx-ksa-1c"] }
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
  ksa_region_codes = ["xx-ksa-1"]
  aws_region       = "xx-ksa-1"
  aws_account_id   = "000000000000"
  api_domain       = "api.example.sa"
  web_domain       = "app.example.sa"
  alert_emails     = ["owner@example.sa"]
}

run "plans_in_ksa_region" {
  command = plan

  assert {
    condition     = aws_iam_role.break_glass.max_session_duration == 3600
    error_message = "break-glass sessions must be at most 1 hour"
  }
  assert {
    condition     = aws_cloudtrail.audit.is_multi_region_trail && aws_cloudtrail.audit.enable_log_file_validation
    error_message = "audit trail must be multi-region with log file validation"
  }
  assert {
    condition     = length(aws_cloudwatch_event_target.break_glass) == 3
    error_message = "every break-glass / secret-read rule must alert the Owner"
  }
}

run "rejects_region_outside_ksa" {
  command = plan
  variables {
    aws_region = "xx-other-1"
  }
  expect_failures = [var.aws_region]
}

run "rejects_empty_ksa_list" {
  command = plan
  variables {
    ksa_region_codes = []
  }
  expect_failures = [var.ksa_region_codes]
}
