# Offline plan tests for the Keycloak runtime (T-0103) with MOCK AWS providers — no credentials, nothing created.
#   terraform init -backend=false && terraform test
# "xx-ksa-1" is a stand-in KSA code (the real one is set by the Owner). Image digest = the one pinned locally.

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
  mock_data "aws_region" {
    defaults = { region = "xx-ksa-1", name = "xx-ksa-1" }
  }
  mock_data "aws_subnets" {
    defaults = { ids = ["subnet-public-a", "subnet-public-b"] }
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

  keycloak_image               = "quay.io/keycloak/keycloak:26.8.2@sha256:b12c63c23040beff917078db3d32acfefae21383dc96362cd4b47dd7a9e3ec43"
  keycloak_auth_domain         = "auth.example.sa"
  keycloak_admin_domain        = "kc-admin.example.sa"
  keycloak_admin_allowed_cidrs = ["10.60.0.0/16"]
}

run "keycloak_off_by_default" {
  command = plan
  assert {
    condition     = length(module.keycloak) == 0
    error_message = "Keycloak must stay off until keycloak_enabled = true (existing production plan unchanged)"
  }
}

run "keycloak_plans_in_ksa" {
  command = plan
  variables {
    keycloak_enabled = true
  }

  # ADR-0017 D6: >= 2 instances, private, no shell.
  assert {
    condition     = module.keycloak[0].plan_facts.desired_count >= 2 && !module.keycloak[0].plan_facts.exec_enabled && !module.keycloak[0].plan_facts.assign_public_ip
    error_message = "Keycloak: >= 2 tasks, ECS exec off, no public IP"
  }
  # Own Multi-AZ DB, encrypted, private, protected, PITR 35 days.
  assert {
    condition = alltrue([
      module.keycloak[0].plan_facts.db_multi_az,
      module.keycloak[0].plan_facts.db_storage_encrypted,
      !module.keycloak[0].plan_facts.db_public,
      module.keycloak[0].plan_facts.db_deletion_protection,
      module.keycloak[0].plan_facts.db_backup_days == 35,
    ])
    error_message = "Keycloak DB must be Multi-AZ, encrypted, private, deletion-protected, 35-day PITR"
  }
  # Admin host private: internal LB, only RFC 1918 admin ranges; public LB forwards exposed paths only.
  assert {
    condition = alltrue([
      module.keycloak[0].plan_facts.admin_lb_internal,
      !module.keycloak[0].plan_facts.public_lb_internal,
      module.keycloak[0].plan_facts.admin_ingress_cidrs == tolist(["10.60.0.0/16"]),
      module.keycloak[0].plan_facts.public_forward_paths == tolist(["/realms/*", "/resources/*"]),
      module.keycloak[0].plan_facts.public_deny_paths == tolist(["/realms/master", "/realms/master/*"]),
      module.keycloak[0].plan_facts.deny_before_forward,
      module.keycloak[0].plan_facts.public_default_status == "404",
    ])
    error_message = "admin console only on the internal LB; public LB: /realms/* + /resources/* only, master realm refused, else 404"
  }
  assert {
    condition     = alltrue([for p in module.keycloak[0].plan_facts.ssl_policies : p == "ELBSecurityPolicy-TLS13-1-2-2021-06"])
    error_message = "both listeners TLS 1.2+ (TLS 1.3 policy)"
  }
  # R7 health checks on the management port.
  assert {
    condition     = module.keycloak[0].plan_facts.health_paths == ["/health/ready", "/health/ready"] && module.keycloak[0].plan_facts.health_ports == ["9000", "9000"]
    error_message = "target groups must check /health/ready on the management port 9000"
  }
  # R4: per-source WAF rate limit on login endpoints, no sampled requests (no IP/header copies).
  assert {
    condition     = module.keycloak[0].plan_facts.waf_aggregate_key == "IP" && module.keycloak[0].plan_facts.waf_login_limit == 100 && !module.keycloak[0].plan_facts.waf_sampled_requests
    error_message = "WAF login rate limit must be per source IP, 100/window by default, sampled requests off"
  }
  # Secrets only through Secrets Manager; no *PASSWORD in plain container env.
  assert {
    condition = alltrue([
      module.keycloak[0].plan_facts.container_secret_names == tolist(["KC_BOOTSTRAP_ADMIN_PASSWORD", "KC_DB_PASSWORD"]),
      length([for n in module.keycloak[0].plan_facts.container_env_names : n if strcontains(n, "PASSWORD")]) == 0,
      module.keycloak[0].plan_facts.secret_names == tolist(["dxhr-production/keycloak/bootstrap-admin", "dxhr-production/keycloak/db", "dxhr-production/keycloak/event-feed-client"]),
    ])
    error_message = "Keycloak passwords come only from its own secrets"
  }
  # Event-feed replay window.
  assert {
    condition     = module.keycloak[0].plan_facts.events_retention_second >= 86400
    error_message = "events must be kept >= 1 day"
  }
  assert {
    condition     = length(module.keycloak[0].alarm_names) == 7
    error_message = "R7: 7 Keycloak alarms"
  }
}

run "rejects_image_without_digest" {
  command = plan
  variables {
    keycloak_enabled = true
    keycloak_image   = "quay.io/keycloak/keycloak:26.8.2"
  }
  expect_failures = [var.keycloak_image]
}

run "rejects_keycloak_older_than_26_8_2" {
  command = plan
  variables {
    keycloak_enabled = true
    keycloak_image   = "quay.io/keycloak/keycloak:26.8.1@sha256:b12c63c23040beff917078db3d32acfefae21383dc96362cd4b47dd7a9e3ec43"
  }
  expect_failures = [var.keycloak_image]
}

run "rejects_public_admin_cidr" {
  command = plan
  variables {
    keycloak_enabled             = true
    keycloak_admin_allowed_cidrs = ["0.0.0.0/0"]
  }
  expect_failures = [var.keycloak_admin_allowed_cidrs]
}