# Managed PostgreSQL (RDS). Private subnets only, TLS forced, storage + backups encrypted with the
# environment's data key. The master password is generated and kept by RDS in Secrets Manager
# (manage_master_user_password) — no human ever types or sees it in normal operation.
# The application does NOT use the master user: it connects with a non-superuser, non-BYPASSRLS role
# created by backend/crates/db/bootstrap/roles.sql (CONSTRAINTS §5.6, ADR-0002 A1.2): app_user (api),
# app_worker (worker), app_migrator (migrations). Their URLs live in the "app/*" secrets (secrets.tf).

module "network" {
  source             = "../network"
  name               = var.name
  region             = local.region
  cidr_block         = var.vpc_cidr
  az_count           = var.az_count
  nat_per_az         = var.nat_per_az
  logs_kms_key_arn   = aws_kms_key.logs.arn
  log_retention_days = var.log_retention_days
}

resource "aws_db_subnet_group" "this" {
  name       = var.name
  subnet_ids = module.network.private_subnet_ids
}

resource "aws_security_group" "db" {
  name        = "${var.name}-db"
  description = "PostgreSQL: only from the ECS tasks of this environment"
  vpc_id      = module.network.vpc_id
}

resource "aws_vpc_security_group_ingress_rule" "db_from_tasks" {
  security_group_id            = aws_security_group.db.id
  referenced_security_group_id = aws_security_group.tasks.id
  ip_protocol                  = "tcp"
  from_port                    = 5432
  to_port                      = 5432
  description                  = "ECS tasks (api, worker, migrations)"
}

resource "aws_db_parameter_group" "this" {
  name   = "${var.name}-pg${split(".", var.db_engine_version)[0]}"
  family = "postgres${split(".", var.db_engine_version)[0]}"

  parameter {
    name  = "rds.force_ssl"
    value = "1"
  }
  # Log DDL and connections for the audit trail; never log statement values (PII-free logging).
  parameter {
    name  = "log_statement"
    value = "ddl"
  }
  parameter {
    name  = "log_connections"
    value = "1"
  }
  parameter {
    name  = "log_disconnections"
    value = "1"
  }
  # Error lines must not carry personal data into CloudWatch (QUALITY §D, PDPL). The default
  # verbosity logs DETAIL, e.g. `Key (email)=(...) already exists`; `terse` drops DETAIL/HINT/QUERY/CONTEXT.
  # The failing SQL text is not logged either (it may embed literals): log_min_error_statement = panic
  # means "only for PANIC", i.e. effectively never. Slow-query and parameter logging stay off.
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

resource "aws_db_instance" "this" {
  identifier     = var.name
  engine         = "postgres"
  engine_version = var.db_engine_version
  instance_class = var.db_instance_class

  allocated_storage     = var.db_allocated_storage_gb
  max_allocated_storage = var.db_allocated_storage_gb * 5
  storage_type          = "gp3"
  storage_encrypted     = true
  kms_key_id            = aws_kms_key.data.arn

  db_name                             = "datropix"
  username                            = "dxhr_master"
  manage_master_user_password         = true
  master_user_secret_kms_key_id       = aws_kms_key.data.arn
  iam_database_authentication_enabled = true

  multi_az               = var.db_multi_az
  db_subnet_group_name   = aws_db_subnet_group.this.name
  vpc_security_group_ids = [aws_security_group.db.id]
  publicly_accessible    = false
  parameter_group_name   = aws_db_parameter_group.this.name

  # Automated backups = point-in-time restore window (daily snapshot + WAL). Encrypted with the data key.
  backup_retention_period  = var.db_backup_retention_days
  backup_window            = "21:00-22:00" # 00:00-01:00 Asia/Riyadh
  maintenance_window       = "fri:22:30-fri:23:30"
  copy_tags_to_snapshot    = true
  delete_automated_backups = false

  deletion_protection       = var.db_deletion_protection
  skip_final_snapshot       = false
  final_snapshot_identifier = "${var.name}-final"

  enabled_cloudwatch_logs_exports = ["postgresql"]
  auto_minor_version_upgrade      = true
  apply_immediately               = false
}
