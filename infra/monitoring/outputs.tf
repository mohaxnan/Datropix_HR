output "alerts_topic_arn" {
  value = aws_sns_topic.alerts.arn
}

output "backup_vault_name" {
  value = aws_backup_vault.this.name
}

output "backup_plan_id" {
  value = aws_backup_plan.this.id
}

output "alarm_names" {
  value = concat(
    [for a in aws_cloudwatch_metric_alarm.service_stopped : a.alarm_name],
    [
      aws_cloudwatch_metric_alarm.api_unhealthy.alarm_name,
      aws_cloudwatch_metric_alarm.api_5xx_rate.alarm_name,
      aws_cloudwatch_metric_alarm.alb_5xx.alarm_name,
      aws_cloudwatch_metric_alarm.api_error_logs.alarm_name,
      aws_cloudwatch_metric_alarm.db_cpu.alarm_name,
      aws_cloudwatch_metric_alarm.db_storage.alarm_name,
    ],
  )
}
