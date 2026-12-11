# Health checks + alerts (R7). Every alarm -> the environment's encrypted alert topic (monitoring module).
# Alarm texts carry resource names and numbers only, never personal data.
#
#   keycloak-public-healthy   < desired_count healthy instances behind the PUBLIC load balancer for 3 min
#   keycloak-admin-healthy    0 healthy instances behind the admin load balancer for 3 min
#   keycloak-running          < desired_count running tasks for 3 min (Container Insights)
#   keycloak-5xx              > 10 target 5xx in 5 min on the public load balancer
#   keycloak-login-blocked    WAF blocked > 50 login requests in 5 min (spraying / brute force from one source)
#   keycloak-db-cpu/storage   own RDS CPU > 80 % for 15 min, free storage < 2 GiB
#   RDS events                failure, failover, low storage, backup/restore problems of the Keycloak DB

locals {
  alarm_common = {
    alarm_actions = [var.alarm_topic_arn]
    ok_actions    = [var.alarm_topic_arn]
  }
}

resource "aws_cloudwatch_metric_alarm" "public_healthy" {
  alarm_name          = "${local.kc}-public-healthy"
  alarm_description   = "Fewer healthy Keycloak instances than desired behind the public login load balancer"
  namespace           = "AWS/ApplicationELB"
  metric_name         = "HealthyHostCount"
  statistic           = "Minimum"
  period              = 60
  evaluation_periods  = 3
  comparison_operator = "LessThanThreshold"
  threshold           = var.desired_count
  treat_missing_data  = "breaching"
  dimensions = {
    LoadBalancer = aws_lb.public.arn_suffix
    TargetGroup  = aws_lb_target_group.public.arn_suffix
  }
  alarm_actions = local.alarm_common.alarm_actions
  ok_actions    = local.alarm_common.ok_actions
}

resource "aws_cloudwatch_metric_alarm" "admin_healthy" {
  alarm_name          = "${local.kc}-admin-healthy"
  alarm_description   = "No healthy Keycloak instance behind the internal admin load balancer"
  namespace           = "AWS/ApplicationELB"
  metric_name         = "HealthyHostCount"
  statistic           = "Minimum"
  period              = 60
  evaluation_periods  = 3
  comparison_operator = "LessThanThreshold"
  threshold           = 1
  treat_missing_data  = "breaching"
  dimensions = {
    LoadBalancer = aws_lb.admin.arn_suffix
    TargetGroup  = aws_lb_target_group.admin.arn_suffix
  }
  alarm_actions = local.alarm_common.alarm_actions
  ok_actions    = local.alarm_common.ok_actions
}

resource "aws_cloudwatch_metric_alarm" "running" {
  alarm_name          = "${local.kc}-running"
  alarm_description   = "Fewer running Keycloak tasks than desired"
  namespace           = "ECS/ContainerInsights"
  metric_name         = "RunningTaskCount"
  statistic           = "Minimum"
  period              = 60
  evaluation_periods  = 3
  comparison_operator = "LessThanThreshold"
  threshold           = var.desired_count
  treat_missing_data  = "breaching"
  dimensions = {
    ClusterName = var.ecs_cluster_name
    ServiceName = aws_ecs_service.keycloak.name
  }
  alarm_actions = local.alarm_common.alarm_actions
  ok_actions    = local.alarm_common.ok_actions
}

resource "aws_cloudwatch_metric_alarm" "target_5xx" {
  alarm_name          = "${local.kc}-5xx"
  alarm_description   = "Keycloak returns 5xx on the public login load balancer"
  namespace           = "AWS/ApplicationELB"
  metric_name         = "HTTPCode_Target_5XX_Count"
  statistic           = "Sum"
  period              = 300
  evaluation_periods  = 1
  comparison_operator = "GreaterThanThreshold"
  threshold           = 10
  treat_missing_data  = "notBreaching"
  dimensions = {
    LoadBalancer = aws_lb.public.arn_suffix
    TargetGroup  = aws_lb_target_group.public.arn_suffix
  }
  alarm_actions = local.alarm_common.alarm_actions
  ok_actions    = local.alarm_common.ok_actions
}

resource "aws_cloudwatch_metric_alarm" "login_blocked" {
  alarm_name          = "${local.kc}-login-blocked"
  alarm_description   = "WAF blocked many login requests (rate limit per source IP): password spraying / brute force"
  namespace           = "AWS/WAFV2"
  metric_name         = "BlockedRequests"
  statistic           = "Sum"
  period              = 300
  evaluation_periods  = 1
  comparison_operator = "GreaterThanThreshold"
  threshold           = 50
  treat_missing_data  = "notBreaching"
  dimensions = {
    WebACL = aws_wafv2_web_acl.keycloak.name
    Region = local.region
    Rule   = "login-endpoints-per-ip"
  }
  alarm_actions = local.alarm_common.alarm_actions
  ok_actions    = local.alarm_common.ok_actions
}

resource "aws_cloudwatch_metric_alarm" "db_cpu" {
  alarm_name          = "${local.kc}-db-cpu"
  alarm_description   = "Keycloak database CPU > 80 % for 15 minutes"
  namespace           = "AWS/RDS"
  metric_name         = "CPUUtilization"
  statistic           = "Average"
  period              = 300
  evaluation_periods  = 3
  comparison_operator = "GreaterThanThreshold"
  threshold           = 80
  dimensions = {
    DBInstanceIdentifier = aws_db_instance.keycloak.identifier
  }
  alarm_actions = local.alarm_common.alarm_actions
  ok_actions    = local.alarm_common.ok_actions
}

resource "aws_cloudwatch_metric_alarm" "db_storage" {
  alarm_name          = "${local.kc}-db-storage"
  alarm_description   = "Keycloak database free storage < 2 GiB"
  namespace           = "AWS/RDS"
  metric_name         = "FreeStorageSpace"
  statistic           = "Minimum"
  period              = 300
  evaluation_periods  = 1
  comparison_operator = "LessThanThreshold"
  threshold           = 2147483648
  dimensions = {
    DBInstanceIdentifier = aws_db_instance.keycloak.identifier
  }
  alarm_actions = local.alarm_common.alarm_actions
  ok_actions    = local.alarm_common.ok_actions
}

resource "aws_db_event_subscription" "keycloak" {
  name             = "${local.kc}-db-events"
  sns_topic        = var.alarm_topic_arn
  source_type      = "db-instance"
  source_ids       = [aws_db_instance.keycloak.identifier]
  event_categories = ["failure", "failover", "low storage", "backup", "recovery", "restoration"]
}
