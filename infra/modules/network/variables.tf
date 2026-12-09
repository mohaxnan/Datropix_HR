variable "name" {
  description = "Name prefix, e.g. dxhr-staging."
  type        = string
}

variable "region" {
  description = "AWS region of the environment (used for the S3 endpoint service name)."
  type        = string
}

variable "cidr_block" {
  description = "VPC CIDR (a /16)."
  type        = string
  default     = "10.40.0.0/16"
}

variable "az_count" {
  description = "Number of availability zones (2 or 3)."
  type        = number
  default     = 2
  validation {
    condition     = var.az_count >= 2 && var.az_count <= 3
    error_message = "az_count must be 2 or 3 (RDS Multi-AZ and the ALB need at least 2)."
  }
}

variable "nat_per_az" {
  description = "true = one NAT gateway per AZ (production). false = one shared NAT (staging, cheaper)."
  type        = bool
  default     = false
}

variable "logs_kms_key_arn" {
  description = "KMS key ARN for CloudWatch log groups."
  type        = string
  nullable    = false # guardrail G6: a log group key can never be null
}

variable "log_retention_days" {
  description = "Retention for the flow-log group."
  type        = number
  default     = 30
}
