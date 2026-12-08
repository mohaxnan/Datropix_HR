# infra/monitoring — alerts + backups module (T-0015)

Terraform module used by every environment (`envs/staging`, `envs/production`). AWS-native only:
CloudWatch alarms, SNS (KMS-encrypted) → e-mail, EventBridge, RDS event subscription, AWS Backup.

- `alerts.tf` — what pages the Owner (list at the top of the file). Runbook: `ai-workspace/knowledge/runbooks/alerts.md`.
- `backup.tf` — daily (+ monthly) AWS Backup plan into a KMS-encrypted vault, same region, automatic expiry.
  Runbook: `ai-workspace/knowledge/runbooks/db-restore.md`.
- `restore-drill/` — offline drill on the REAL schema (T-0048): `roles.sql` + every migration + synthetic seed →
  backup → restore into a fresh server → compare fingerprints + roles / RLS / isolation checks.

```
sh infra/monitoring/restore-drill/run.sh     # from the repo root; Linux/macOS sh or Git Bash; Docker only
```
Details and negative controls: `ai-workspace/knowledge/runbooks/db-restore.md` §C.

Alert e-mail addresses are personal data: only in the operator's `*.tfvars` (gitignored), never in git.
