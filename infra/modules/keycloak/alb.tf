# Two load balancers (ADR-0017 D6 "admin console never on the internet"):
#   public  internet-facing, auth_domain. Forwards ONLY /realms/* and /resources/* (Keycloak's "exposed paths");
#           /realms/master/* is refused (the admin realm is not public); /admin, /metrics, /health -> 404.
#           WAF in front (waf.tf): per-source rate limit on the login endpoints (R4).
#   admin   INTERNAL (private subnets), admin_domain. Reachable only from admin_allowed_cidrs (VPN/bastion, RFC 1918)
#           and from the app tasks (event-feed job -> admin REST API). Never has a public IP.
# Both: TLS 1.2+ (TLS 1.3 policy), invalid headers dropped, health check = Keycloak /health/ready on port 9000.

# ---------- Security groups ----------
resource "aws_security_group" "public_lb" {
  name        = "${local.kc}-public-lb"
  description = "Public HTTPS load balancer for the Keycloak login pages"
  vpc_id      = var.vpc_id
}

resource "aws_vpc_security_group_ingress_rule" "public_lb" {
  for_each          = { https = 443, http = 80 }
  security_group_id = aws_security_group.public_lb.id
  ip_protocol       = "tcp"
  from_port         = each.value
  to_port           = each.value
  cidr_ipv4         = "0.0.0.0/0"
  description       = each.key == "https" ? "HTTPS" : "HTTP (redirect to HTTPS only)"
}

resource "aws_security_group" "admin_lb" {
  name        = "${local.kc}-admin-lb"
  description = "INTERNAL HTTPS load balancer for the Keycloak admin console + admin API"
  vpc_id      = var.vpc_id
}

resource "aws_vpc_security_group_ingress_rule" "admin_lb_cidrs" {
  for_each          = toset(var.admin_allowed_cidrs)
  security_group_id = aws_security_group.admin_lb.id
  ip_protocol       = "tcp"
  from_port         = 443
  to_port           = 443
  cidr_ipv4         = each.value
  description       = "admins (VPN / bastion, private range)"
}

resource "aws_vpc_security_group_ingress_rule" "admin_lb_from_app" {
  security_group_id            = aws_security_group.admin_lb.id
  referenced_security_group_id = var.app_tasks_security_group_id
  ip_protocol                  = "tcp"
  from_port                    = 443
  to_port                      = 443
  description                  = "app tasks (worker event-feed job reads realm events via the admin API)"
}

resource "aws_vpc_security_group_egress_rule" "lb_to_tasks" {
  for_each = {
    public_http       = { sg = aws_security_group.public_lb.id, port = local.http_port }
    public_management = { sg = aws_security_group.public_lb.id, port = local.management_port }
    admin_http        = { sg = aws_security_group.admin_lb.id, port = local.http_port }
    admin_management  = { sg = aws_security_group.admin_lb.id, port = local.management_port }
  }
  security_group_id            = each.value.sg
  referenced_security_group_id = aws_security_group.tasks.id
  ip_protocol                  = "tcp"
  from_port                    = each.value.port
  to_port                      = each.value.port
  description                  = "to Keycloak tasks (${each.key})"
}

# ---------- Load balancers ----------
resource "aws_lb" "public" {
  name                       = substr("${local.kc}-pub", 0, 32)
  load_balancer_type         = "application"
  internal                   = false
  subnets                    = var.public_subnet_ids
  security_groups            = [aws_security_group.public_lb.id]
  drop_invalid_header_fields = true
  enable_deletion_protection = var.environment == "production"
}

resource "aws_lb" "admin" {
  name                       = substr("${local.kc}-adm", 0, 32)
  load_balancer_type         = "application"
  internal                   = true
  subnets                    = var.private_subnet_ids
  security_groups            = [aws_security_group.admin_lb.id]
  drop_invalid_header_fields = true
  enable_deletion_protection = var.environment == "production"
}

resource "aws_lb_target_group" "public" {
  name        = substr("${local.kc}-pub", 0, 32)
  port        = local.http_port
  protocol    = "HTTP"
  target_type = "ip"
  vpc_id      = var.vpc_id

  health_check {
    port                = tostring(local.management_port)
    path                = "/health/ready"
    matcher             = "200"
    interval            = 15
    timeout             = 5
    healthy_threshold   = 2
    unhealthy_threshold = 3
  }
  deregistration_delay = 60
  # Login flows keep state in the Infinispan cluster, so no stickiness is required; a short one avoids needless
  # cross-node lookups during a login.
  stickiness {
    type            = "lb_cookie"
    cookie_duration = 300
    enabled         = true
  }
}

resource "aws_lb_target_group" "admin" {
  name        = substr("${local.kc}-adm", 0, 32)
  port        = local.http_port
  protocol    = "HTTP"
  target_type = "ip"
  vpc_id      = var.vpc_id

  health_check {
    port                = tostring(local.management_port)
    path                = "/health/ready"
    matcher             = "200"
    interval            = 15
    timeout             = 5
    healthy_threshold   = 2
    unhealthy_threshold = 3
  }
  deregistration_delay = 60
}

# ---------- Certificates (ACM, DNS validation, environment region) ----------
resource "aws_acm_certificate" "this" {
  for_each          = { public = var.auth_domain, admin = var.admin_domain }
  domain_name       = each.value
  validation_method = "DNS"
  lifecycle {
    create_before_destroy = true
  }
}

# Keyed by the static names (public/admin), not by computed values, so the plan never has unknown for_each keys.
# ACM validates through PUBLIC DNS for both names (the admin name's A record lives only in the private zone).
resource "aws_route53_record" "validation" {
  for_each = var.route53_zone_id == null ? {} : { public = var.auth_domain, admin = var.admin_domain }
  zone_id  = var.route53_zone_id
  name     = one([for o in aws_acm_certificate.this[each.key].domain_validation_options : o.resource_record_name])
  type     = one([for o in aws_acm_certificate.this[each.key].domain_validation_options : o.resource_record_type])
  records  = [one([for o in aws_acm_certificate.this[each.key].domain_validation_options : o.resource_record_value])]
  ttl      = 300
}

resource "aws_acm_certificate_validation" "this" {
  for_each                = aws_acm_certificate.this
  certificate_arn         = each.value.arn
  validation_record_fqdns = var.route53_zone_id == null ? null : [aws_route53_record.validation[each.key].fqdn]
}

# ---------- Public listener: exposed paths only ----------
resource "aws_lb_listener" "public_https" {
  load_balancer_arn = aws_lb.public.arn
  port              = 443
  protocol          = "HTTPS"
  ssl_policy        = "ELBSecurityPolicy-TLS13-1-2-2021-06"
  certificate_arn   = aws_acm_certificate_validation.this["public"].certificate_arn
  default_action {
    type = "fixed-response"
    fixed_response {
      content_type = "text/plain"
      message_body = "Not found"
      status_code  = "404"
    }
  }
}

resource "aws_lb_listener" "public_http" {
  load_balancer_arn = aws_lb.public.arn
  port              = 80
  protocol          = "HTTP"
  default_action {
    type = "redirect"
    redirect {
      port        = "443"
      protocol    = "HTTPS"
      status_code = "HTTP_301"
    }
  }
}

# The admin realm (master) is never served publicly: refused before the forward rule.
resource "aws_lb_listener_rule" "public_deny_master" {
  listener_arn = aws_lb_listener.public_https.arn
  priority     = 10
  action {
    type = "fixed-response"
    fixed_response {
      content_type = "text/plain"
      message_body = "Not found"
      status_code  = "404"
    }
  }
  condition {
    path_pattern {
      values = ["/realms/master", "/realms/master/*"]
    }
  }
}

resource "aws_lb_listener_rule" "public_exposed_paths" {
  listener_arn = aws_lb_listener.public_https.arn
  priority     = 20
  action {
    type             = "forward"
    target_group_arn = aws_lb_target_group.public.arn
  }
  condition {
    path_pattern {
      values = ["/realms/*", "/resources/*"]
    }
  }
  condition {
    host_header {
      values = [var.auth_domain]
    }
  }
}

# ---------- Admin listener (internal) ----------
resource "aws_lb_listener" "admin_https" {
  load_balancer_arn = aws_lb.admin.arn
  port              = 443
  protocol          = "HTTPS"
  ssl_policy        = "ELBSecurityPolicy-TLS13-1-2-2021-06"
  certificate_arn   = aws_acm_certificate_validation.this["admin"].certificate_arn
  default_action {
    type             = "forward"
    target_group_arn = aws_lb_target_group.admin.arn
  }
}

# ---------- DNS ----------
resource "aws_route53_record" "public" {
  count   = var.route53_zone_id == null ? 0 : 1
  zone_id = var.route53_zone_id
  name    = var.auth_domain
  type    = "A"
  alias {
    name                   = aws_lb.public.dns_name
    zone_id                = aws_lb.public.zone_id
    evaluate_target_health = true
  }
}

resource "aws_route53_record" "admin" {
  count   = var.admin_route53_zone_id == null ? 0 : 1
  zone_id = var.admin_route53_zone_id
  name    = var.admin_domain
  type    = "A"
  alias {
    name                   = aws_lb.admin.dns_name
    zone_id                = aws_lb.admin.zone_id
    evaluate_target_health = true
  }
}
