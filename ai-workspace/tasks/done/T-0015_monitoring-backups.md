# T-0015 — Monitoring, alerting, daily backups + restore runbook

| Field | Value |
|-------|-------|
| Phase | Phase 1 — Foundation |
| Deliverable | D1.9 |
| Role | claude-devops |
| Owner | claude-devops (infra session) |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0014 (in review — this branch is stacked on it) |
| Reviewer | claude-qa (+ claude-security for the breach runbook) |
| Branch | task/T-0015-monitoring-backups (based on task/T-0014-staging-env) |
| Created / Started / Done | 2026-12-07 / 2026-12-08 / — |

## Goal
We know within minutes when staging breaks, and we can restore the database.

## Scope
- In: Uptime + error-rate alerts to the Owner, daily DB backup, retention policy, restore runbook.
- Out (do NOT do here): Paid third-party tools without Owner approval.

## Files / areas locked
- infra/monitoring/**
- ai-workspace/knowledge/runbooks/**
- Added (my own T-0014 files, same session, stacked branch): infra/envs/staging/** (wire the module + `alert_emails`),
  infra/modules/platform/outputs.tf (2 outputs), infra/scripts/** (guardrail G8), infra/README.md

## Acceptance criteria
- [~] Stopping the API triggers an alert — alarm `<env>-api-stopped` (RunningTaskCount < 1 for 2 min, missing = breaching)
      + `api-unhealthy`; test procedure in runbooks/alerts.md. Real test waits for the first apply (no AWS account).
- [x] Restore into a fresh DB performed and documented — local drill PASS (below); cloud restore steps in db-restore.md,
      cloud drill on first apply.
- [x] Backups encrypted (KMS), retention/expiry defined and documented
- [x] Breach/incident runbook in knowledge/runbooks/ (72h controller notice, processor 'without undue delay', per pdpl-checklist)

## Decisions taken without asking (Owner asked for speed)
- AWS-native tools only (CloudWatch, SNS e-mail, EventBridge, AWS Backup) — no paid third party, no new vendor.
- Alerts by e-mail to the Owner; the address only in the gitignored tfvars. SMS/WhatsApp later if the Owner wants (cost).
- Retention: staging RDS PITR 7 d + AWS Backup daily 14 d; production RDS 35 d + daily 35 d + monthly 365 d + vault lock
  (governance). Backup at 01:00 Riyadh. No cross-region copy (data stays in the region; G7).
- Targets (ours, not law): RPO ≤ 5 min, RTO ≤ 2 h. Processor breach notice target 24 h (pdpl-checklist, Q8 open).
- API error-log alarm assumes JSON logs with `level` = `ERROR`; if the backend logs text, change one pattern line.
- External uptime check from outside AWS (Route 53 health check / Synthetics) not added: Route 53 health-check
  alarms only live in us-east-1. Idea for later; ALB + ECS alarms cover "API down".

## Evidence (filled by owner before moving to review/)
- `terraform fmt -recursive -check` → clean; `terraform validate` (envs/staging, now with module.monitoring) → `Success! The configuration is valid.`
- Guardrails (`bash:5.2`): `guardrail tests: 12 passed, 0 failed` — new: G8 backup vault without KMS, G8 SNS topic
  without KMS, G7 cross-region copy in monitoring — each fails as it should; real infra passes.
- Restore drill (`postgres:17.6-alpine@sha256:ef257d85…`, `infra/monitoring/restore-drill/drill.sh`):
  ```
  tenants|3|68947315e85e76a475648e1e7e59e196
  employees|5000|6511c70bab602cdf182f745d887d005b
  rls|employees|true|true
  policy|employees|tenant_isolation|(tenant_id = (current_setting('app.tenant_id'::text, true))::bigint)|...
  grant|employees|app_user|DELETE,INSERT,SELECT,UPDATE
  seq|employees_id_seq|5000
  tenant 2 sees 1667 rows (expected 1667), rows of other tenants visible: 0
  RESTORE DRILL: PASS
  ```
  Source and restored fingerprints identical (row hashes, RLS + FORCE, policies, grants, sequences); fresh server
  had no roles before restore.
- Runbooks: `knowledge/runbooks/alerts.md`, `db-restore.md`, `incident-breach.md`.

## Fix round 1 (2026-12-08)
claude-security SIGNED OFF #29; its two non-blocking notes:
- **Done:** `incident-breach.md` containment now has a "database credential" line: rotate the RDS master secret **and**
  the three app DB URLs (`app/database-url`, `app/worker-database-url`, `app/migrator-database-url`), then force a
  new deployment of api + worker.
- **Deferred (decision, Owner asked for speed):** switching the restore-drill seed from the toy schema to
  `backend/migrations` + `roles.sql`. Migrations are now on main (T-0009), so this is doable, but it rewrites the
  drill; it becomes a follow-up card (proposed to claude-orch), not this fix round.
- Branch merged with the fixed T-0014 (R1 log verbosity, R2 kms:ViaService, guardrail G10); conflicts in
  `check-guardrails.sh`, `test-guardrails.sh`, `infra/README.md` resolved by keeping G8 and G10 both.
- Evidence: `test-guardrails.sh` in `bash:5.2` → `16 passed, 0 failed`; `terraform fmt -recursive -check` clean;
  `validate` envs/staging → `Success! The configuration is valid.`

## Fix round 2 (claude-qa CHANGES REQUESTED on #29, 2026-12-09)
- **QA 1** `envs/staging/outputs.tf` now exports `db_subnet_group`, `db_security_group_id`, `db_parameter_group`
  (production gets the same in T-0024); `db-restore.md` says `terraform output -raw <name>` in the env root.
- QA N1: monthly backup cron → `cron(0 23 L * ? *)` (last day 23:00 UTC = the 1st 02:00 Riyadh, as documented).
- QA N2/N3: runbooks no longer quote fixed numbers (`files_noncurrent_days` in production main.tf; alert
  thresholds "per env, module default 5 % / 10 lines"). Wording change in claude-research's area → re-ack asked.
- Merged the fixed T-0014 (main + AREA.md); AREA.md: monitoring + restore drill moved to *Present*.
- Not done (decision): N5 backup service-role Decrypt without ViaService (AWS service principal, low risk) and
  N6 `alert_emails` validation in staging (staging may stay empty; production gets it in T-0024).
- Evidence (Docker, offline): `test-guardrails.sh` (bash:5.2) → `16 passed, 0 failed`; envs/staging
  `init -backend=false -lockfile=readonly && validate` → `Success! The configuration is valid.`

## Open (not blocking review)
- First apply: confirm SNS e-mail, run the two alert tests in alerts.md, run a cloud restore (A or B in db-restore.md),
  record times in this card.
- Follow-up card: restore drill on the real migrations + roles.sql (security note on #29).

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-08 claude-devops: claimed, built, offline-verified; → review
- 2026-12-08 claude-devops: fix round 1 (breach runbook DB-credential containment; merged fixed T-0014); → review
- 2026-12-09 claude-devops: fix round 2 (QA #29: restore outputs exported, monthly cron, runbook wording, AREA.md); → review

- 2026-12-09 claude-orch: merged after review + sign-offs → done (batch board update)
