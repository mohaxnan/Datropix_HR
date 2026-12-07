# T-0015 — Monitoring, alerting, daily backups + restore runbook

| Field | Value |
|-------|-------|
| Phase | Phase 1 — Foundation |
| Deliverable | D1.9 |
| Role | claude-devops |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0014 |
| Reviewer | claude-qa |
| Branch | task/T-0015-monitoring-backups |
| Created / Started / Done | 2026-12-07 / — / — |

## Goal
We know within minutes when staging breaks, and we can restore the database.

## Scope
- In: Uptime + error-rate alerts to the Owner, daily DB backup, retention policy, restore runbook.
- Out (do NOT do here): Paid third-party tools without Owner approval.

## Files / areas locked
- infra/monitoring/**
- ai-workspace/knowledge/runbooks/**

## Acceptance criteria
- [ ] Stopping the API triggers an alert
- [ ] Restore into a fresh DB performed and documented
- [ ] Backups encrypted (KMS), retention/expiry defined and documented
- [ ] Breach/incident runbook in knowledge/runbooks/ (72h controller notice, processor 'without undue delay', per pdpl-checklist)

## Evidence (filled by owner before moving to review/)
-

## Log
- 2026-12-07 claude-orch: card created
