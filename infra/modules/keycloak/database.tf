# Keycloak's OWN PostgreSQL (ADR-0017 D6): own RDS instance, Multi-AZ, own KMS key, private subnets only, TLS forced,
# encrypted automated backups in the same region (no cross-region copy: guardrail G7), plus the environment's AWS
# Backup plan (backup.tf). Only the Keycloak tasks can connect. The password is write-only (secrets.tf).

resource "aws_db_subnet_group" "keycloak" {
  name       = local.kc
  subnet_ids = var.private_subnet_ids
}

resource "aws_security_group" "db" {
  name        = "${local.kc}-db"
  description = "Keycloak PostgreSQL: only from the Keycloak tasks"
  vpc_id      = var.vpc_id
}

resource "aws_vpc_security_group_ingress_rule" "db_from_keycloak" {
  security_group_id            = aws_security_group.db.id
  referenced_security_group_id = aws_security_group.tasks.id
  ip_protocol                  = "tcp"
  from_port                    = 5432
  to_port                      = 5432
  description                  = "Keycloak tasks"
}

resource "aws_db_parameter_group" "keycloak" {
  name   = "${local.kc}-pg${split(".", var.db_engine_version)[0]}"
  family = "postgres${split(".", var.db_engine_version)[0]}"

  parameter {
    name  = "rds.force_ssl"
    value = "1"
  }
  parameter {
    name  = "log_statement"
    value = "ddl"
  }
  parameter {
    name  = "log_connections"
    value = "1"
  }
  # Same PII-free error logging as the app database (guardrail G10): no DETAIL lines, no failing SQL text.
  parameter {
    name  = "log_error_verbosity"
    value = "terse"
  }
  parameter {
    name  = "log_min_error_statement"
    value = "panic"
  }
  parameter {
    name  = "log_min_duration_statement"
    value = "-1"
  }
}

resource "aws_cloudwatch_log_group" "db" {
  name              = "/aws/rds/instance/${local.kc}/postgresql"
  retention_in_days = var.log_retention_days
  kms_key_id        = var.logs_kms_key_arn
}

resource "aws_db_instance" "keycloak" {
  identifier     = local.kc
  engine         = "postgres"
  engine_version = var.db_engine_version
  instance_class = var.db_instance_class

  allocated_storage     = var.db_allocated_storage_gb
  max_allocated_storage = var.db_allocated_storage_gb * 5
  storage_type          = "gp3"
  storage_encrypted     = true
  kms_key_id            = aws_kms_key.keycloak.arn

  db_name             = "keycloak"
  username            = "keycloak"
  password_wo         = ephemeral.random_password.keycloak["db"].result
  password_wo_version = var.db_password_version

  multi_az               = true
  db_subnet_group_name   = aws_db_subnet_group.keycloak.name
  vpc_security_group_ids = [aws_security_group.db.id]
  publicly_accessible    = false
  parameter_group_name   = aws_db_parameter_group.keycloak.name

  backup_retention_period  = var.db_backup_retention_days
  backup_window            = "21:00-22:00" # 00:00-01:00 Asia/Riyadh
  maintenance_window       = "fri:22:30-fri:23:30"
  copy_tags_to_snapshot    = true
  delete_automated_backups = false

  deletion_protection       = true
  skip_final_snapshot       = false
  final_snapshot_identifier = "${local.kc}-final"

  enabled_cloudwatch_logs_exports = ["postgresql"]
  auto_minor_version_upgrade      = true
  apply_immediately               = false

  depends_on = [aws_cloudwatch_log_group.db]
}
