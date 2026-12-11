output "public_lb_dns_name" {
  value = aws_lb.public.dns_name
}

output "admin_lb_dns_name" {
  description = "Internal only: resolves to private IPs."
  value       = aws_lb.admin.dns_name
}

output "service_name" {
  value = aws_ecs_service.keycloak.name
}

output "db_instance_arn" {
  value = aws_db_instance.keycloak.arn
}

output "kms_key_arn" {
  value = aws_kms_key.keycloak.arn
}

output "execution_role_name" {
  description = "The only role that reads the Keycloak secrets (production secret-read alerts must list it: follow-up issue)."
  value       = aws_iam_role.execution.name
}

output "secret_arns" {
  value = { for k, s in aws_secretsmanager_secret.keycloak : k => s.arn }
}

output "waf_web_acl_arn" {
  value = aws_wafv2_web_acl.keycloak.arn
}

output "events_retention_seconds" {
  description = "Set as eventsExpiration + adminEventsExpiration in every tenant realm (realm baseline)."
  value       = var.events_retention_seconds
}

output "alarm_names" {
  value = [
    aws_cloudwatch_metric_alarm.public_healthy.alarm_name,
    aws_cloudwatch_metric_alarm.admin_healthy.alarm_name,
    aws_cloudwatch_metric_alarm.running.alarm_name,
    aws_cloudwatch_metric_alarm.target_5xx.alarm_name,
    aws_cloudwatch_metric_alarm.login_blocked.alarm_name,
    aws_cloudwatch_metric_alarm.db_cpu.alarm_name,
    aws_cloudwatch_metric_alarm.db_storage.alarm_name,
  ]
}

# Plan-time facts for envs/*/tests/keycloak.tftest.hcl (tests may not declare module blocks: guardrail G0).
output "plan_facts" {
  value = {
    desired_count           = aws_ecs_service.keycloak.desired_count
    exec_enabled            = aws_ecs_service.keycloak.enable_execute_command
    assign_public_ip        = one(aws_ecs_service.keycloak.network_configuration).assign_public_ip
    db_multi_az             = aws_db_instance.keycloak.multi_az
    db_storage_encrypted    = aws_db_instance.keycloak.storage_encrypted
    db_public               = aws_db_instance.keycloak.publicly_accessible
    db_deletion_protection  = aws_db_instance.keycloak.deletion_protection
    db_backup_days          = aws_db_instance.keycloak.backup_retention_period
    public_lb_internal      = aws_lb.public.internal
    admin_lb_internal       = aws_lb.admin.internal
    admin_ingress_cidrs     = sort([for r in aws_vpc_security_group_ingress_rule.admin_lb_cidrs : r.cidr_ipv4])
    public_forward_paths    = sort(flatten([for c in aws_lb_listener_rule.public_exposed_paths.condition : [for p in c.path_pattern : p.values]]))
    public_deny_paths       = sort(flatten([for c in aws_lb_listener_rule.public_deny_master.condition : [for p in c.path_pattern : p.values]]))
    deny_before_forward     = aws_lb_listener_rule.public_deny_master.priority < aws_lb_listener_rule.public_exposed_paths.priority
    public_default_status   = one(one(aws_lb_listener.public_https.default_action).fixed_response).status_code
    ssl_policies            = [aws_lb_listener.public_https.ssl_policy, aws_lb_listener.admin_https.ssl_policy]
    health_paths            = [one(aws_lb_target_group.public.health_check).path, one(aws_lb_target_group.admin.health_check).path]
    health_ports            = [one(aws_lb_target_group.public.health_check).port, one(aws_lb_target_group.admin.health_check).port]
    waf_login_limit         = var.login_rate_limit
    waf_aggregate_key       = one(one(one([for r in aws_wafv2_web_acl.keycloak.rule : r if r.name == "login-endpoints-per-ip"]).statement).rate_based_statement).aggregate_key_type
    waf_sampled_requests    = anytrue([for r in aws_wafv2_web_acl.keycloak.rule : one(r.visibility_config).sampled_requests_enabled])
    secret_names            = sort([for s in aws_secretsmanager_secret.keycloak : s.name])
    container_env_names     = sort([for e in local.kc_env : e.name])
    container_secret_names  = sort([for s in local.kc_secrets : s.name])
    backup_selection_plan   = aws_backup_selection.keycloak.plan_id
    events_retention_second = var.events_retention_seconds
  }
}

output "dns_validation_records" {
  description = "CNAMEs to add at the DNS provider when route53_zone_id is null."
  value = {
    for k, c in aws_acm_certificate.this : k => [
      for o in c.domain_validation_options : { name = o.resource_record_name, type = o.resource_record_type, value = o.resource_record_value }
    ]
  }
}
