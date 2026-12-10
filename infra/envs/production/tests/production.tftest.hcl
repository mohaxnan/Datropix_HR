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
    condition     = length(aws_cloudwatch_event_target.break_glass) == 7
    error_message = "every break-glass / secret-read rule must alert the Owner"
  }
  assert {
    condition = alltrue([
      aws_cloudwatch_event_rule.break_glass_used.state == "ENABLED_WITH_ALL_CLOUDTRAIL_MANAGEMENT_EVENTS",
      aws_cloudwatch_event_rule.break_glass_assumed.state == "ENABLED_WITH_ALL_CLOUDTRAIL_MANAGEMENT_EVENTS",
      aws_cloudwatch_event_rule.secret_read_by_human.state == "ENABLED_WITH_ALL_CLOUDTRAIL_MANAGEMENT_EVENTS",
      aws_cloudwatch_event_rule.secret_read_by_root_or_user.state == "ENABLED_WITH_ALL_CLOUDTRAIL_MANAGEMENT_EVENTS",
    ])
    error_message = "break-glass rules must receive read-only management events (GetSecretValue)"
  }
  assert {
    condition     = strcontains(aws_cloudwatch_event_rule.secret_read_by_root_or_user.event_pattern, "IAMUser") && strcontains(aws_cloudwatch_event_rule.secret_read_by_root_or_user.event_pattern, "Root")
    error_message = "secret reads by root / IAM users must alert too"
  }
  # PR #60 review S1: a normal deploy (bootstrap exec role reads the master secret) is silent; any other
  # read still alerts, and the bootstrap task started outside its state machine or redefined alerts.
  assert {
    condition = alltrue([
      strcontains(aws_cloudwatch_event_rule.secret_read_by_human.event_pattern, "dxhr-production-api-ecs-exec"),
      strcontains(aws_cloudwatch_event_rule.secret_read_by_human.event_pattern, "dxhr-production-worker-ecs-exec"),
      strcontains(aws_cloudwatch_event_rule.secret_read_by_human.event_pattern, "dxhr-production-bootstrap-exec"),
      !strcontains(aws_cloudwatch_event_rule.secret_read_by_human.event_pattern, "dxhr-production-ecs-execution"),
    ])
    error_message = "secret_read_by_human must exclude exactly the per-service ECS execution roles and the bootstrap execution role"
  }
  # T-0063: any read of the migrator URL by a role other than the bootstrap execution role alerts.
  assert {
    condition = alltrue([
      aws_cloudwatch_event_rule.migrator_url_read.state == "ENABLED_WITH_ALL_CLOUDTRAIL_MANAGEMENT_EVENTS",
      strcontains(aws_cloudwatch_event_rule.migrator_url_read.event_pattern, "dxhr-production/app/migrator-database-url"),
      strcontains(aws_cloudwatch_event_rule.migrator_url_read.event_pattern, "dxhr-production-bootstrap-exec"),
      !strcontains(aws_cloudwatch_event_rule.migrator_url_read.event_pattern, "api-ecs-exec"),
      strcontains(aws_cloudwatch_event_rule.migrator_url_read.event_pattern, "IAMUser"),
    ])
    error_message = "a migrator URL read by anyone but the bootstrap execution role must alert"
  }
  assert {
    condition = alltrue([
      aws_cloudwatch_event_rule.bootstrap_run_outside_state_machine.state == "ENABLED_WITH_ALL_CLOUDTRAIL_MANAGEMENT_EVENTS",
      strcontains(aws_cloudwatch_event_rule.bootstrap_run_outside_state_machine.event_pattern, "dxhr-production-bootstrap-sfn"),
      strcontains(aws_cloudwatch_event_rule.bootstrap_run_outside_state_machine.event_pattern, "RunTask"),
      strcontains(aws_cloudwatch_event_rule.bootstrap_run_outside_state_machine.event_pattern, "IAMUser"),
    ])
    error_message = "bootstrap-migrate started by anyone but its state machine must alert"
  }
  assert {
    condition = alltrue([
      strcontains(aws_cloudwatch_event_rule.bootstrap_definition_changed.event_pattern, "RegisterTaskDefinition"),
      strcontains(aws_cloudwatch_event_rule.bootstrap_definition_changed.event_pattern, "UpdateStateMachine"),
      strcontains(aws_cloudwatch_event_rule.bootstrap_definition_changed.event_pattern, "dxhr-production-bootstrap-exec"),
    ])
    error_message = "a new bootstrap revision / changed state machine must alert"
  }
  # T-0067: the patterns are JSON templates; the rendered text must be valid JSON (T-0077: break_glass_assumed's
  # role ARN is now known at plan, so it is checked here too).
  assert {
    condition = alltrue([for p in [
      aws_cloudwatch_event_rule.break_glass_used.event_pattern,
      aws_cloudwatch_event_rule.break_glass_assumed.event_pattern,
      aws_cloudwatch_event_rule.secret_read_by_human.event_pattern,
      aws_cloudwatch_event_rule.secret_read_by_root_or_user.event_pattern,
      aws_cloudwatch_event_rule.bootstrap_run_outside_state_machine.event_pattern,
      aws_cloudwatch_event_rule.bootstrap_definition_changed.event_pattern,
      aws_cloudwatch_event_rule.migrator_url_read.event_pattern,
    ] : can(jsondecode(p))])
    error_message = "every alert event pattern must render to valid JSON"
  }
  assert {
    condition     = jsondecode(aws_cloudwatch_event_rule.secret_read_by_human.event_pattern).detail.userIdentity.sessionContext.sessionIssuer.userName[0]["anything-but"] == ["dxhr-production-api-ecs-exec", "dxhr-production-browser-runner-ecs-exec", "dxhr-production-worker-ecs-exec", "dxhr-production-bootstrap-exec"]
    error_message = "placeholder expected_secret_readers_json: secret_read_by_human anything-but list must be exactly the per-service execution roles + bootstrap-exec (keep test-event-patterns.sh in step)"
  }
  # T-0077 item 3 (claude-qa N6): one assert per template placeholder, pinning the value that
  # infra/scripts/test-event-patterns.sh render() substitutes. That script fails if a placeholder has no
  # "placeholder <name>" assert here, so the offline render cannot drift from what Terraform renders.
  assert {
    condition     = jsondecode(aws_cloudwatch_event_rule.break_glass_used.event_pattern).detail.userIdentity.sessionContext.sessionIssuer.userName == ["dxhr-production-break-glass"]
    error_message = "placeholder break_glass_role_name: break_glass_used must match the break-glass role name"
  }
  assert {
    condition     = jsondecode(aws_cloudwatch_event_rule.break_glass_assumed.event_pattern).detail.requestParameters.roleArn == ["arn:aws:iam::000000000000:role/dxhr-production-break-glass"]
    error_message = "placeholder break_glass_role_arn: break_glass_assumed must match the break-glass role ARN"
  }
  assert {
    condition = alltrue([
      jsondecode(aws_cloudwatch_event_rule.bootstrap_run_outside_state_machine.event_pattern).detail.requestParameters.taskDefinition[0].wildcard == "*dxhr-production-bootstrap-migrate*",
      jsondecode(aws_cloudwatch_event_rule.bootstrap_definition_changed.event_pattern).detail["$or"][0].requestParameters.family == ["dxhr-production-bootstrap-migrate"],
      jsondecode(aws_cloudwatch_event_rule.bootstrap_definition_changed.event_pattern).detail["$or"][2].requestParameters.stateMachineArn[0].wildcard == "*:stateMachine:dxhr-production-bootstrap-migrate",
    ])
    error_message = "placeholder bootstrap_family: bootstrap rules must name the bootstrap-migrate family / state machine"
  }
  assert {
    condition     = jsondecode(aws_cloudwatch_event_rule.bootstrap_run_outside_state_machine.event_pattern).detail["$or"][0].userIdentity.sessionContext.sessionIssuer.userName[0]["anything-but"] == "dxhr-production-bootstrap-sfn"
    error_message = "placeholder bootstrap_sfn_role: only the bootstrap state machine role may run the task silently"
  }
  assert {
    condition = alltrue([
      jsondecode(aws_cloudwatch_event_rule.migrator_url_read.event_pattern).detail["$or"][0].userIdentity.sessionContext.sessionIssuer.userName[0]["anything-but"] == "dxhr-production-bootstrap-exec",
      jsondecode(aws_cloudwatch_event_rule.bootstrap_definition_changed.event_pattern).detail["$or"][1].requestParameters.executionRoleArn[0].wildcard == "*:role/dxhr-production-bootstrap-exec",
    ])
    error_message = "placeholder bootstrap_exec_role: migrator / definition rules must name the bootstrap execution role"
  }
  assert {
    # T-0086: the secretId match sits in both GetSecretValue branches of detail["$or"] (role / root-or-user).
    condition = alltrue([
      for b in [0, 1] : jsondecode(aws_cloudwatch_event_rule.migrator_url_read.event_pattern).detail["$or"][b].requestParameters.secretId[0].wildcard == "*dxhr-production/app/migrator-database-url*"
    ])
    error_message = "placeholder migrator_url_secret_name: migrator_url_read must match the migrator URL secret name"
  }
  # T-0071 (security #91 N1): the same rule watches the role-passwords secret.
  assert {
    condition = alltrue([
      for b in [0, 1] : jsondecode(aws_cloudwatch_event_rule.migrator_url_read.event_pattern).detail["$or"][b].requestParameters.secretId[1].wildcard == "*dxhr-production/db/role-passwords*"
    ])
    error_message = "placeholder role_passwords_secret_name: migrator_url_read must also match the role-passwords secret name"
  }
  # T-0071 (security N2, qa 91-m1): G13 is lexical; this checks the VALUE the execution-role Allow is built from
  # (module output = local.service_db_secret, the only map the Allow reads — G13 (h) keeps it the only one).
  assert {
    condition     = module.platform.execution_db_secret_keys == { api = "app/database-url", worker = "app/worker-database-url" }
    error_message = "service execution roles may read only their own DB URL (api → app/database-url, worker → app/worker-database-url); never the migrator URL or role passwords"
  }
  # The break-glass container definition is only known after apply (module outputs inside it);
  # its "no log driver / valueFrom only" rules are enforced offline by guardrail G9 instead.
  assert {
    condition     = aws_ecs_task_definition.break_glass_psql.family == "dxhr-production-break-glass-psql"
    error_message = "the dedicated break-glass psql task definition must exist"
  }
  assert {
    condition     = length([for s in aws_cloudtrail.audit.event_selector : s if length(s.data_resource) == 1]) == 1
    error_message = "files bucket data events must be on by default"
  }
}

run "files_data_events_can_be_turned_off" {
  command = plan
  variables {
    files_bucket_data_events = false
  }
  assert {
    condition     = length(aws_cloudtrail.audit.event_selector[0].data_resource) == 0
    error_message = "data events must be off when files_bucket_data_events = false"
  }
}

run "rejects_region_outside_ksa" {
  command = plan
  variables {
    aws_region = "xx-other-1"
  }
  expect_failures = [var.aws_region]
}

# The operator list is not trusted: a non-KSA code fails even when it is listed as "KSA".
run "rejects_uae_even_if_listed" {
  command = plan
  variables {
    ksa_region_codes = ["me-central-1"]
    aws_region       = "me-central-1"
  }
  expect_failures = [var.aws_region]
}

run "rejects_bahrain_even_if_listed" {
  command = plan
  variables {
    ksa_region_codes = ["me-south-1"]
    aws_region       = "me-south-1"
  }
  expect_failures = [var.aws_region]
}

run "rejects_eu_even_if_listed" {
  command = plan
  variables {
    ksa_region_codes = ["eu-west-1"]
    aws_region       = "eu-west-1"
  }
  expect_failures = [var.aws_region]
}

run "rejects_us_even_if_listed" {
  command = plan
  variables {
    ksa_region_codes = ["us-east-1"]
    aws_region       = "us-east-1"
  }
  expect_failures = [var.aws_region]
}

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

run "rejects_empty_ksa_list" {
  command = plan
  variables {
    ksa_region_codes = []
  }
  expect_failures = [var.ksa_region_codes]
}

# T-0049: production runs the bootstrap-migrate image only when pinned by digest.
run "bootstrap_task_with_digest_image" {
  command = plan
  variables {
    bootstrap_migrate_image = "000000000000.dkr.ecr.xx-ksa-1.amazonaws.com/dxhr-production/bootstrap-migrate@sha256:0000000000000000000000000000000000000000000000000000000000000000"
  }
  assert {
    condition     = module.platform.bootstrap_task_family == "dxhr-production-bootstrap-migrate"
    error_message = "bootstrap-migrate task family missing"
  }
  assert {
    condition     = module.platform.bootstrap_runner_role_name == "dxhr-production-bootstrap-sfn" && module.platform.bootstrap_state_machine_name == "dxhr-production-bootstrap-migrate"
    error_message = "production bootstrap runs only through its state machine; names must match the S1 alert rules"
  }
}

run "rejects_bootstrap_image_by_tag" {
  command = plan
  variables {
    bootstrap_migrate_image = "000000000000.dkr.ecr.xx-ksa-1.amazonaws.com/dxhr-production/bootstrap-migrate:v1"
  }
  expect_failures = [var.bootstrap_migrate_image]
}

# T-0075: the bootstrap image repository exists from the first apply; it is never an ECS service.
run "bootstrap_image_repository_but_no_service" {
  command = plan
  assert {
    condition     = alltrue([for r in ["api", "worker", "bootstrap-migrate"] : contains(keys(module.platform.ecr_repository_urls), r)])
    error_message = "ECR repositories must include api, worker and bootstrap-migrate"
  }
  assert {
    condition     = !contains(module.platform.ecs_service_names, "bootstrap-migrate") && !contains(keys(module.platform.ecs_execution_role_names), "bootstrap-migrate")
    error_message = "bootstrap-migrate must never be an ECS service or get a service execution role"
  }
}

# T-0082: the pinned bootstrap-migrate digest can never be expired by ECR (only untagged images expire there).
run "ecr_lifecycle_never_expires_the_pinned_image" {
  command = plan
  assert {
    condition     = alltrue([for r in jsondecode(module.platform.ecr_lifecycle_policies["bootstrap-migrate"]).rules : r.selection.tagStatus == "untagged" && r.action.type == "expire"])
    error_message = "bootstrap-migrate lifecycle may expire untagged images only (a tagged rule could expire the pinned digest)"
  }
}
