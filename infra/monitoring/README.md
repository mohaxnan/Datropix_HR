# infra/monitoring — alerts + backups module (T-0015)

Terraform module used by every environment (`envs/staging`, `envs/production`). AWS-native only:
CloudWatch alarms, SNS (KMS-encrypted) → e-mail, EventBridge, RDS event subscription, AWS Backup.

- `alerts.tf` — what pages the Owner (list at the top of the file). Runbook: `ai-workspace/knowledge/runbooks/alerts.md`.
- `backup.tf` — daily (+ monthly) AWS Backup plan into a KMS-encrypted vault, same region, automatic expiry.
  Runbook: `ai-workspace/knowledge/runbooks/db-restore.md`.
- `restore-drill/` — offline drill: backup → restore into a fresh server → compare fingerprints + RLS check.

```
docker run --rm --name dxhr-devops-restore-drill --user postgres \
  -v "<repo>/infra/monitoring/restore-drill:/drill:ro" \
  postgres:17.6-alpine@sha256:ef257d85f76e48da1c64832459b59fcaba1a4dac97bf5d7450c77753542eee94 sh /drill/drill.sh
```
(Git Bash: write the mount as `//c/...:/drill:ro` and the script path as `//drill/drill.sh`.)

Alert e-mail addresses are personal data: only in the operator's `*.tfvars` (gitignored), never in git.
