# Runbook — alerts (what each alert means, what to do)

Source: `infra/monitoring/alerts.tf` (T-0015). All alerts go to one SNS topic `<env>-alerts` (KMS-encrypted)
→ e-mail to the Owner. The address lives only in the operator's `*.tfvars` (gitignored). After the first
apply the Owner must click **Confirm subscription** in the AWS e-mail, or nothing arrives.

Alert texts hold resource names and numbers only — never personal data. Do not paste logs that contain
personal data into chat, issues or this repo.

## First 5 minutes (any alert)
1. Open the alarm in CloudWatch (region of the environment). Note the time it started.
2. Is it production? If data might have been exposed → go to `incident-breach.md` NOW (72 h clock).
3. Check the last deploy: GitHub Actions → deploy workflow run. A bad release is the most likely cause.
4. Write a line in the incident log (time, alarm, what you saw) — even if it turns out to be nothing.

## service-stopped
`<env>-api-stopped` / `<env>-worker-stopped`: the ECS service has 0 running tasks for 2 minutes.
- ECS → cluster `<env>` → service → **Events** and **Stopped tasks → Stopped reason**.
- Typical: image tag missing in ECR, secret empty (`inject_database_url` on before the secret has a value),
  health check failing → circuit breaker rolled back, out-of-memory.
- Fix: roll back to the last good tag: `infra/deploy/deploy.sh <env> <previous-sha>` (production needs the approved job).

## api-unhealthy
The load balancer sees no healthy API target. Tasks may be running but `/health` fails (DB down, bad config).
Check the API log group `/<env>/api` and the `db-*` alarms.

## api-5xx-rate / alb-5xx
More than `error_rate_percent` of API requests failed (min 20 requests; set per env — module default 5 %,
production sets its own lower value in `envs/production/main.tf`), or the ALB itself answered 5xx (no target).
Look at the API log for the first error after the start time. Roll back if it began with a deploy.

## api-error-logs
More than the env's ERROR-line threshold in 5 minutes (module default 10). Assumes JSON logs with `"level":"ERROR"`; if the backend logs text,
change the filter pattern (see T-0015 card).

## db
`db-cpu` (> 80 % for 15 min) or `db-storage` (< 2 GiB free; storage autoscaling goes up to 5× the base size),
plus RDS events (failure, failover, low storage, backup/restore problems). For failover in Multi-AZ:
nothing to do unless it repeats. For data loss or corruption → `db-restore.md`.

## backup failed
An AWS Backup job FAILED / ABORTED / EXPIRED. AWS Backup console → Jobs → the job → status message.
Run a manual backup the same day (`aws backup start-backup-job ...`). Two failures in a row = P1.

## A final settlement keeps answering LEAVE_NOT_APPLIED
No alert; HR reports it. If the job that applies a decided leave has failed for good, "try again in a moment" does not help: run it again. As `app_user`, in one transaction:
1. `SELECT set_config('app.tenant_id', '<tenant id>', true);`
2. `SELECT id, kind, payload->'event'->>'entity_ref' AS leave_or_change_id, last_error, finished_at FROM jobs WHERE outcome = 'dead' AND kind IN ('leave.request.decided', 'leave.change.decided') ORDER BY finished_at DESC;`
   No row: the worker is behind or stopped, see service-stopped. Else remove the cause in `last_error` first.
3. `INSERT INTO jobs (tenant_id, kind, payload, max_attempts) SELECT tenant_id, kind, payload, max_attempts FROM jobs WHERE id = '<job id>';` and commit. A leave that is
   already applied is left alone.

## Test that alerts work (do this after the first apply, and after any change to alerts)
1. Plumbing only: `aws cloudwatch set-alarm-state --alarm-name <env>-api-stopped --state-value ALARM --state-reason "alert test"`
   → e-mail within ~1 min. It returns to OK by itself at the next evaluation.
2. Real test (staging only): `aws ecs update-service --cluster <env> --service api --desired-count 0`
   → `<env>-api-stopped` and `<env>-api-unhealthy` e-mails within ~3 min.
   Then `--desired-count 1` → OK e-mails. Record both times in the T-0015 / T-0024 card.
