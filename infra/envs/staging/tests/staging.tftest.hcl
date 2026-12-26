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
  alert_emails   = ["owner@example.sa"]
}

# T-0016 review F8: like production, staging refuses an apply that would alert nobody.
run "rejects_no_alert_recipient" {
  command = plan
  variables {
    alert_emails = []
  }
  expect_failures = [var.alert_emails]
}

run "rejects_malformed_alert_recipient" {
  command = plan
  variables {
    alert_emails = ["not-an-address"]
  }
  expect_failures = [var.alert_emails]
}

# T-0071 (security #91 N2, qa 91-m1): G13 is lexical; this pins the VALUE every service execution-role Allow is
# built from (module output = local.service_db_secret; G13 (h) keeps it the only source of an app/* secret Allow).
# The rendered IAM JSON itself cannot be asserted here: aws_iam_policy_document is a mocked data source above.
run "service_execution_roles_read_only_their_own_db_url" {
  command = plan
  assert {
    condition     = module.platform.execution_db_secret_keys == { api = "app/database-url", worker = "app/worker-database-url" }
    error_message = "service execution roles may read only their own DB URL; never the migrator URL or the role passwords"
  }
  assert {
    condition     = module.platform.db_role_passwords_secret_name == "dxhr-staging/db/role-passwords" && module.platform.migrator_url_secret_name == "dxhr-staging/app/migrator-database-url"
    error_message = "bootstrap-only secret names changed: update the G13 guard, the production alert and the event-pattern tests"
  }
}

# T-0049: no image yet → no bootstrap task (and no RunTask grant); with a pinned image → the task exists.
run "no_bootstrap_task_without_image" {
  command = plan
  assert {
    condition     = module.platform.bootstrap_task_family == null
    error_message = "bootstrap-migrate must not be created before its image exists"
  }
}

run "bootstrap_task_with_pinned_image" {
  command = plan
  variables {
    bootstrap_migrate_image = "000000000000.dkr.ecr.me-central-1.amazonaws.com/dxhr-staging/bootstrap-migrate@sha256:0000000000000000000000000000000000000000000000000000000000000000"
  }
  assert {
    condition     = module.platform.bootstrap_task_family == "dxhr-staging-bootstrap-migrate"
    error_message = "bootstrap-migrate task family missing"
  }
  # PR #60 review B1: it runs only through its Terraform state machine (pinned revision; G11 checks the policy text).
  assert {
    condition     = module.platform.bootstrap_state_machine_name == "dxhr-staging-bootstrap-migrate"
    error_message = "bootstrap-migrate must have its state machine"
  }
  assert {
    condition     = module.platform.bootstrap_runner_role_name == "dxhr-staging-bootstrap-sfn"
    error_message = "the state machine role must exist (the only RunTask principal)"
  }
}

run "no_bootstrap_state_machine_without_image" {
  command = plan
  assert {
    condition     = module.platform.bootstrap_state_machine_name == null && module.platform.bootstrap_runner_role_name == null
    error_message = "no state machine / runner role before the bootstrap image exists"
  }
}

run "rejects_latest_bootstrap_image" {
  command = plan
  variables {
    bootstrap_migrate_image = "000000000000.dkr.ecr.me-central-1.amazonaws.com/dxhr-staging/bootstrap-migrate:latest"
  }
  expect_failures = [var.bootstrap_migrate_image]
}

# PR #124 B1: the deploy role can push to the bootstrap-migrate repository, so a tag pin (even an immutable
# commit-sha tag) is rejected; only a digest pins the reviewed image.
run "rejects_tag_pinned_bootstrap_image" {
  command = plan
  variables {
    bootstrap_migrate_image = "000000000000.dkr.ecr.me-central-1.amazonaws.com/dxhr-staging/bootstrap-migrate:0123456789abcdef0123456789abcdef01234567"
  }
  expect_failures = [var.bootstrap_migrate_image]
}

run "rejects_tag_plus_digest_bootstrap_image" {
  command = plan
  variables {
    bootstrap_migrate_image = "000000000000.dkr.ecr.me-central-1.amazonaws.com/dxhr-staging/bootstrap-migrate:v1@sha256:0000000000000000000000000000000000000000000000000000000000000000"
  }
  expect_failures = [var.bootstrap_migrate_image]
}

# T-0075: the bootstrap image has its own repository from the first apply (deploy.sh pushes it with every release,
# before any image is pinned), but it is never an ECS service, never gets a service execution role.
run "bootstrap_image_repository_but_no_service" {
  command = plan
  assert {
    condition     = toset(keys(module.platform.ecr_repository_urls)) == toset(["api", "worker", "browser-runner", "bootstrap-migrate"])
    error_message = "ECR repositories must be the services plus bootstrap-migrate"
  }
  assert {
    condition     = !contains(module.platform.ecs_service_names, "bootstrap-migrate") && !contains(keys(module.platform.ecs_execution_role_names), "bootstrap-migrate")
    error_message = "bootstrap-migrate must never be an ECS service or get a service execution role"
  }
}

# T-0082: the pinned bootstrap-migrate digest can never be expired by ECR (only untagged images expire there);
# the service repositories keep the 30-image rule.
run "ecr_lifecycle_never_expires_the_pinned_image" {
  command = plan
  assert {
    condition     = alltrue([for r in jsondecode(module.platform.ecr_lifecycle_policies["bootstrap-migrate"]).rules : r.selection.tagStatus == "untagged" && r.action.type == "expire"])
    error_message = "bootstrap-migrate lifecycle may expire untagged images only (a tagged rule could expire the pinned digest)"
  }
  assert {
    condition     = alltrue([for s in ["api", "worker", "browser-runner"] : jsondecode(module.platform.ecr_lifecycle_policies[s]).rules[0].selection.countNumber == 30])
    error_message = "service repositories keep the last 30 images"
  }
}

# T-0116 s707-5: the login callback (?code=) and the invite page (?token=) carry secrets in the URL.
run "web_never_passes_url_secrets_on" {
  command = plan
  assert {
    condition     = module.platform.web_url_secret_facts.referrer_policy == "no-referrer"
    error_message = "the web distribution must send Referrer-Policy: no-referrer"
  }
  assert {
    condition     = !module.platform.web_url_secret_facts.access_logs
    error_message = "web access logs would record the query string (invite token, login code)"
  }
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
