# Alerts → one encrypted SNS topic → e-mail to the Owner. AWS-native only (CloudWatch, SNS, EventBridge,
# RDS events): no paid third-party tool (card scope). Alert texts carry resource names and metric values
# only — never personal data.
#
# What pages the Owner:
#   service-stopped   an ECS service (api, worker) has 0 running tasks for 2 minutes   ← "stop the API" test
#   api-unhealthy     the load balancer sees 0 healthy API targets for 2 minutes
#   api-5xx-rate      > error_rate_percent of API requests fail (5xx) over 5 minutes
#   alb-5xx           the load balancer itself returns 5xx (no target answered)
#   api-error-logs    > error_log_threshold ERROR lines in the API log in 5 minutes
#   db-cpu / db-storage   RDS CPU > 80 % for 15 min, free storage < 2 GiB
#   RDS events        failure, failover, low storage, backup/restore problems
#   backup failed     any AWS Backup job FAILED / ABORTED / EXPIRED (backup.tf)

# ---------- KMS key for the alert topic (AWS services must be allowed to use it) ----------
data "aws_iam_policy_document" "alerts_key" {
  statement {
    sid       = "AccountAdmin"
    actions   = ["kms:*"]
    resources = ["*"]
    principals {
      type        = "AWS"
      identifiers = ["arn:${local.partition}:iam::${local.account_id}:root"]
    }
  }
  statement {
    sid       = "AwsServicesPublishEncrypted"
    actions   = ["kms:Decrypt", "kms:GenerateDataKey*"]
    resources = ["*"]
    principals {
      type = "Service"
      identifiers = [
        "cloudwatch.amazonaws.com",
        "events.amazonaws.com",
        "backup.amazonaws.com",
        "events.rds.amazonaws.com",
      ]
    }
  }
}

resource "aws_kms_key" "alerts" {
  description             = "${var.name} alert topic"
  enable_key_rotation     = true
  deletion_window_in_days = 30
  policy                  = data.aws_iam_policy_document.alerts_key.json
}

resource "aws_kms_alias" "alerts" {
  name          = "alias/${var.name}-alerts"
  target_key_id = aws_kms_key.alerts.key_id
}

# ---------- SNS topic ----------
resource "aws_sns_topic" "alerts" {
  name              = "${var.name}-alerts"
  kms_master_key_id = aws_kms_key.alerts.arn
}

data "aws_iam_policy_document" "alerts_topic" {
  statement {
    sid       = "AwsServicesPublish"
    actions   = ["sns:Publish"]
    resources = [aws_sns_topic.alerts.arn]
    principals {
      type = "Service"
      identifiers = [
        "cloudwatch.amazonaws.com",
        "events.amazonaws.com",
        "backup.amazonaws.com",
        "events.rds.amazonaws.com",
      ]
    }
    condition {
      test     = "StringEquals"
      variable = "aws:SourceAccount"
      values   = [local.account_id]
    }
  }
}

resource "aws_sns_topic_policy" "alerts" {
  arn    = aws_sns_topic.alerts.arn
  policy = data.aws_iam_policy_document.alerts_topic.json
}

resource "aws_sns_topic_subscription" "email" {
  for_each  = toset(var.alert_emails)
  topic_arn = aws_sns_topic.alerts.arn
  protocol  = "email"
  endpoint  = each.value
}

locals {
  alarm_actions = [aws_sns_topic.alerts.arn]
}

# ---------- Service stopped (Container Insights is enabled on the cluster, platform/ecs.tf) ----------
resource "aws_cloudwatch_metric_alarm" "service_stopped" {
  for_each            = toset(var.watched_services)
  alarm_name          = "${var.name}-${each.value}-stopped"
  alarm_description   = "${each.value}: no running task for 2 minutes. Runbook: ai-workspace/knowledge/runbooks/alerts.md#service-stopped"
  namespace           = "ECS/ContainerInsights"
  metric_name         = "RunningTaskCount"
  dimensions          = { ClusterName = var.ecs_cluster_name, ServiceName = each.value }
  statistic           = "Minimum"
  period              = 60
  evaluation_periods  = 2
  threshold           = 1
  comparison_operator = "LessThanThreshold"
  treat_missing_data  = "breaching" # no metric = nothing running
  alarm_actions       = local.alarm_actions
  ok_actions          = local.alarm_actions
}

# ---------- API health through the load balancer ----------
resource "aws_cloudwatch_metric_alarm" "api_unhealthy" {
  alarm_name          = "${var.name}-api-unhealthy"
  alarm_description   = "No healthy API target behind the load balancer for 2 minutes. Runbook: alerts.md#api-unhealthy"
  namespace           = "AWS/ApplicationELB"
  metric_name         = "HealthyHostCount"
  dimensions          = { LoadBalancer = var.alb_arn_suffix, TargetGroup = var.api_target_group_arn_suffix }
  statistic           = "Minimum"
  period              = 60
  evaluation_periods  = 2
  threshold           = 1
  comparison_operator = "LessThanThreshold"
  treat_missing_data  = "breaching"
  alarm_actions       = local.alarm_actions
  ok_actions          = local.alarm_actions
}

resource "aws_cloudwatch_metric_alarm" "api_5xx_rate" {
  alarm_name          = "${var.name}-api-5xx-rate"
  alarm_description   = "More than ${var.error_rate_percent}% of API requests returned 5xx over 5 minutes. Runbook: alerts.md#api-5xx-rate"
  evaluation_periods  = 1
  threshold           = var.error_rate_percent
  comparison_operator = "GreaterThanThreshold"
  treat_missing_data  = "notBreaching"
  alarm_actions       = local.alarm_actions
  ok_actions          = local.alarm_actions

  metric_query {
    id          = "rate"
    expression  = "IF(requests >= 20, 100 * errors / requests, 0)"
    label       = "API 5xx %"
    return_data = true
  }
  metric_query {
    id = "errors"
    metric {
      namespace   = "AWS/ApplicationELB"
      metric_name = "HTTPCode_Target_5XX_Count"
      dimensions  = { LoadBalancer = var.alb_arn_suffix, TargetGroup = var.api_target_group_arn_suffix }
      stat        = "Sum"
      period      = 300
    }
  }
  metric_query {
    id = "requests"
    metric {
      namespace   = "AWS/ApplicationELB"
      metric_name = "RequestCount"
      dimensions  = { LoadBalancer = var.alb_arn_suffix, TargetGroup = var.api_target_group_arn_suffix }
      stat        = "Sum"
      period      = 300
    }
  }
}

resource "aws_cloudwatch_metric_alarm" "alb_5xx" {
  alarm_name          = "${var.name}-alb-5xx"
  alarm_description   = "The load balancer itself returned more than 10 5xx in 5 minutes (no API target answered). Runbook: alerts.md#alb-5xx"
  namespace           = "AWS/ApplicationELB"
  metric_name         = "HTTPCode_ELB_5XX_Count"
  dimensions          = { LoadBalancer = var.alb_arn_suffix }
  statistic           = "Sum"
  period              = 300
  evaluation_periods  = 1
  threshold           = 10
  comparison_operator = "GreaterThanThreshold"
  treat_missing_data  = "notBreaching"
  alarm_actions       = local.alarm_actions
  ok_actions          = local.alarm_actions
}

# ---------- Application error logs ----------
# Assumes JSON logs with a "level" field (tracing JSON format). If the backend logs plain text, change the
# pattern to "ERROR" — tracked in the T-0015 card.
resource "aws_cloudwatch_log_metric_filter" "api_errors" {
  name           = "${var.name}-api-error-logs"
  log_group_name = var.api_log_group_name
  pattern        = "{ $.level = \"ERROR\" }"
  metric_transformation {
    namespace = "DatropixHR/${var.name}"
    name      = "ApiErrorLogLines"
    value     = "1"
  }
}

resource "aws_cloudwatch_metric_alarm" "api_error_logs" {
  alarm_name          = "${var.name}-api-error-logs"
  alarm_description   = "More than ${var.error_log_threshold} ERROR log lines from the API in 5 minutes. Runbook: alerts.md#api-error-logs"
  namespace           = "DatropixHR/${var.name}"
  metric_name         = "ApiErrorLogLines"
  statistic           = "Sum"
  period              = 300
  evaluation_periods  = 1
  threshold           = var.error_log_threshold
  comparison_operator = "GreaterThanThreshold"
  treat_missing_data  = "notBreaching"
  alarm_actions       = local.alarm_actions
  depends_on          = [aws_cloudwatch_log_metric_filter.api_errors]
}

# ---------- Database ----------
resource "aws_cloudwatch_metric_alarm" "db_cpu" {
  alarm_name          = "${var.name}-db-cpu"
  alarm_description   = "RDS CPU above 80% for 15 minutes. Runbook: alerts.md#db"
  namespace           = "AWS/RDS"
  metric_name         = "CPUUtilization"
  dimensions          = { DBInstanceIdentifier = var.db_instance_id }
  statistic           = "Average"
  period              = 300
  evaluation_periods  = 3
  threshold           = 80
  comparison_operator = "GreaterThanThreshold"
  treat_missing_data  = "missing"
  alarm_actions       = local.alarm_actions
  ok_actions          = local.alarm_actions
}

resource "aws_cloudwatch_metric_alarm" "db_storage" {
  alarm_name          = "${var.name}-db-storage"
  alarm_description   = "RDS free storage below ${var.db_free_storage_min_gib} GiB. Runbook: alerts.md#db"
  namespace           = "AWS/RDS"
  metric_name         = "FreeStorageSpace"
  dimensions          = { DBInstanceIdentifier = var.db_instance_id }
  statistic           = "Minimum"
  period              = 300
  evaluation_periods  = 1
  threshold           = var.db_free_storage_min_gib * 1024 * 1024 * 1024 # metric is in bytes
  comparison_operator = "LessThanThreshold"
  treat_missing_data  = "missing"
  alarm_actions       = local.alarm_actions
  ok_actions          = local.alarm_actions
}

resource "aws_db_event_subscription" "db" {
  name        = "${var.name}-db-events"
  sns_topic   = aws_sns_topic.alerts.arn
  source_type = "db-instance"
  source_ids  = [var.db_instance_id]
  event_categories = [
    "availability", "backup", "failover", "failure", "low storage", "maintenance",
    "recovery", "restoration",
  ]
}
