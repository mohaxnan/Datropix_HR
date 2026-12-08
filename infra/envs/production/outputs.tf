output "region" {
  value = module.platform.region
}

output "deploy_role_arn" {
  description = "GitHub environment 'production' variable AWS_DEPLOY_ROLE_ARN (Owner = required reviewer)."
  value       = module.platform.deploy_role_arn
}

output "ecr_repository_urls" {
  value = module.platform.ecr_repository_urls
}

output "ecs_cluster_name" {
  value = module.platform.ecs_cluster_name
}

output "web_bucket" {
  value = module.platform.web_bucket
}

output "cloudfront_distribution_id" {
  value = module.platform.cloudfront_distribution_id
}

output "dns_validation_records" {
  value = module.platform.dns_validation_records
}

output "dns_records_to_point" {
  value = module.platform.dns_records_to_point
}

output "app_secret_arns" {
  value = module.platform.app_secret_arns
}

output "db_instance_id" {
  value = module.platform.db_instance_id
}

output "alerts_topic_arn" {
  value = module.monitoring.alerts_topic_arn
}

output "backup_vault_name" {
  value = module.monitoring.backup_vault_name
}

output "break_glass_role_arn" {
  value = aws_iam_role.break_glass.arn
}

output "audit_bucket" {
  value = aws_s3_bucket.audit.bucket
}
