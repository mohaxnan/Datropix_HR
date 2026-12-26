output "region" {
  value = local.region
}

output "vpc_id" {
  value = module.network.vpc_id
}

output "kms_data_key_arn" {
  value = aws_kms_key.data.arn
}

output "kms_logs_key_arn" {
  value = aws_kms_key.logs.arn
}

output "db_instance_id" {
  value = aws_db_instance.this.identifier
}

output "db_instance_arn" {
  value = aws_db_instance.this.arn
}

output "db_master_secret_arn" {
  description = "RDS-managed master secret (break-glass only)."
  value       = aws_db_instance.this.master_user_secret[0].secret_arn
}

output "db_address" {
  description = "RDS host name (private). Used by the break-glass psql task definition."
  value       = aws_db_instance.this.address
}

output "db_subnet_group" {
  value = aws_db_subnet_group.this.name
}

output "db_security_group_id" {
  value = aws_security_group.db.id
}

output "db_parameter_group" {
  value = aws_db_parameter_group.this.name
}

output "files_bucket" {
  value = aws_s3_bucket.files.bucket
}

output "files_bucket_arn" {
  value = aws_s3_bucket.files.arn
}

output "api_log_group_name" {
  value = aws_cloudwatch_log_group.service["api"].name
}

output "web_bucket" {
  value = aws_s3_bucket.web.bucket
}

output "cloudfront_distribution_id" {
  value = aws_cloudfront_distribution.web.id
}

output "cloudfront_domain" {
  value = aws_cloudfront_distribution.web.domain_name
}

# T-0116 s707-5: plan facts of the web distribution (tftest): secrets in page URLs never leave by Referer or logs.
output "web_url_secret_facts" {
  value = {
    referrer_policy = one(one(aws_cloudfront_response_headers_policy.web.security_headers_config).referrer_policy).referrer_policy
    access_logs     = length(aws_cloudfront_distribution.web.logging_config) > 0
  }
}

output "alb_dns_name" {
  value = aws_lb.api.dns_name
}

output "alb_arn_suffix" {
  value = aws_lb.api.arn_suffix
}

output "api_target_group_arn_suffix" {
  value = aws_lb_target_group.api.arn_suffix
}

output "ecs_cluster_name" {
  value = aws_ecs_cluster.this.name
}

output "ecs_service_names" {
  value = [for s in aws_ecs_service.this : s.name]
}

output "ecr_repository_urls" {
  value = { for k, r in aws_ecr_repository.this : k => r.repository_url }
}

# T-0082: lifecycle policy JSON per repository (tftests prove the pinned bootstrap-migrate image cannot expire).
output "ecr_lifecycle_policies" {
  value = { for k, p in aws_ecr_lifecycle_policy.this : k => p.policy }
}

output "deploy_role_arn" {
  description = "Put this ARN in the GitHub environment variable AWS_DEPLOY_ROLE_ARN (a variable, not a secret)."
  value       = aws_iam_role.deploy.arn
}

output "ecs_execution_role_names" {
  description = "Per-service ECS execution role names (T-0063). Each reads only its own DB URL secret."
  value       = { for k, r in aws_iam_role.execution : k => r.name }
}

output "migrator_url_secret_name" {
  description = "Secret name of the app_migrator URL. Only <name>-bootstrap-exec may read it (production alert on any other read)."
  value       = aws_secretsmanager_secret.app["app/migrator-database-url"].name
}

output "app_secret_arns" {
  value = { for k, s in aws_secretsmanager_secret.app : k => s.arn }
}

output "bootstrap_task_family" {
  description = "Task definition family of the one-off bootstrap-migrate task (null until bootstrap_migrate_image is set)."
  value       = local.bootstrap_enabled ? aws_ecs_task_definition.bootstrap_migrate[0].family : null
}

output "bootstrap_state_machine_arn" {
  description = "The ONLY way to run bootstrap-migrate: aws stepfunctions start-execution --state-machine-arn <this> (deploy role). null until bootstrap_migrate_image is set."
  value       = local.bootstrap_enabled ? aws_sfn_state_machine.bootstrap_migrate[0].arn : null
}

output "bootstrap_state_machine_name" {
  value = local.bootstrap_enabled ? aws_sfn_state_machine.bootstrap_migrate[0].name : null
}

output "bootstrap_runner_role_name" {
  description = "The only principal with ecs:RunTask on the bootstrap task (Step Functions role)."
  value       = local.bootstrap_enabled ? aws_iam_role.bootstrap_sfn[0].name : null
}

output "bootstrap_task_definition_arn" {
  description = "The pinned revision (with :<rev>) the state machine runs."
  value       = local.bootstrap_enabled ? aws_ecs_task_definition.bootstrap_migrate[0].arn : null
}

output "db_role_passwords_secret_arn" {
  value = aws_secretsmanager_secret.db_role_passwords.arn
}

output "db_role_passwords_secret_name" {
  description = "Secret name of the app role passwords. Only <name>-bootstrap-exec may read it (production alert on any other read, T-0071)."
  value       = aws_secretsmanager_secret.db_role_passwords.name
}

output "execution_db_secret_keys" {
  description = "The ONLY app/* secret each service execution role may read (T-0071: the tftests check that no bootstrap-only secret is in it; the policy Allow is built from this map alone — guardrail G13)."
  value       = local.service_db_secret
}

output "private_subnet_ids" {
  value = module.network.private_subnet_ids
}

output "tasks_security_group_id" {
  value = aws_security_group.tasks.id
}

output "dns_validation_records" {
  description = "CNAMEs the Owner adds at the DNS provider when route53_zone_id is null."
  value = concat(
    [for o in aws_acm_certificate.api.domain_validation_options : { name = o.resource_record_name, type = o.resource_record_type, value = o.resource_record_value }],
    [for o in aws_acm_certificate.web.domain_validation_options : { name = o.resource_record_name, type = o.resource_record_type, value = o.resource_record_value }],
  )
}

output "dns_records_to_point" {
  description = "Hosts to point at AWS when DNS is not in Route 53 (CNAME)."
  value = {
    (var.api_domain) = aws_lb.api.dns_name
    (var.web_domain) = aws_cloudfront_distribution.web.domain_name
  }
}
