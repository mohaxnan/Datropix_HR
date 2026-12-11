# Edge rate limit (R4, ADR-0017 D5): AWS WAF on the PUBLIC Keycloak load balancer, per source IP.
#   login-endpoints  /realms/*/login-actions/* (password, OTP, reset forms) and the OIDC token endpoint:
#                    > login_rate_limit requests per IP per window -> that IP is blocked (403) until it drops below.
#                    Keycloak's own brute-force lockout (per user, 5 -> 15 min) stays the second layer; this one
#                    stops password spraying across many users from one source.
#   whole-host       > global_rate_limit requests per IP per window on any path.
# Sampled requests are OFF (they would store client IPs and headers in the WAF console); metrics only.

locals {
  waf_text_transformations = [
    { priority = 0, type = "URL_DECODE" },
    { priority = 1, type = "LOWERCASE" },
  ]
}

resource "aws_wafv2_web_acl" "keycloak" {
  name        = "${local.kc}-public"
  description = "Keycloak public login: per-source rate limits (R4)"
  scope       = "REGIONAL"

  default_action {
    allow {}
  }

  rule {
    name     = "login-endpoints-per-ip"
    priority = 10
    action {
      block {}
    }
    statement {
      rate_based_statement {
        limit                 = var.login_rate_limit
        evaluation_window_sec = var.login_rate_window_sec
        aggregate_key_type    = "IP"
        scope_down_statement {
          or_statement {
            statement {
              byte_match_statement {
                search_string         = "/login-actions/"
                positional_constraint = "CONTAINS"
                field_to_match {
                  uri_path {}
                }
                dynamic "text_transformation" {
                  for_each = local.waf_text_transformations
                  content {
                    priority = text_transformation.value.priority
                    type     = text_transformation.value.type
                  }
                }
              }
            }
            statement {
              byte_match_statement {
                search_string         = "/protocol/openid-connect/token"
                positional_constraint = "ENDS_WITH"
                field_to_match {
                  uri_path {}
                }
                dynamic "text_transformation" {
                  for_each = local.waf_text_transformations
                  content {
                    priority = text_transformation.value.priority
                    type     = text_transformation.value.type
                  }
                }
              }
            }
          }
        }
      }
    }
    visibility_config {
      cloudwatch_metrics_enabled = true
      metric_name                = "${local.kc}-login-rate"
      sampled_requests_enabled   = false
    }
  }

  rule {
    name     = "whole-host-per-ip"
    priority = 20
    action {
      block {}
    }
    statement {
      rate_based_statement {
        limit                 = var.global_rate_limit
        evaluation_window_sec = var.login_rate_window_sec
        aggregate_key_type    = "IP"
      }
    }
    visibility_config {
      cloudwatch_metrics_enabled = true
      metric_name                = "${local.kc}-host-rate"
      sampled_requests_enabled   = false
    }
  }

  visibility_config {
    cloudwatch_metrics_enabled = true
    metric_name                = "${local.kc}-public"
    sampled_requests_enabled   = false
  }
}

resource "aws_wafv2_web_acl_association" "public" {
  resource_arn = aws_lb.public.arn
  web_acl_arn  = aws_wafv2_web_acl.keycloak.arn
}
