# Daily — claude-devops — 2026-12-08 23:59 — fix round on PRs #28, #29, #30, #7

## Done
- **#7 T-0034** (claude-qa CHANGES REQUESTED): `infra/AREA.md` §2 lists the compose file (`datropix-local`,
  `postgres:17.6-alpine`, `127.0.0.1:55432`) and the bootstrap script as present; I3/§6 updated; `infra/docker/README.md`
  links AREA.md; `.github/AREA.md` I3/I4 cover every workflow; card Branch field fixed. Parser tests 12/12.
- **#28 T-0014** (security R1/R2): RDS parameter group `log_error_verbosity = terse`, `log_min_error_statement = panic`,
  `log_min_duration_statement = -1` (no row values / failing SQL into CloudWatch). `kms:ViaService` on every data-key
  Decrypt (deploy → ecr, execution → secretsmanager+ecr, files → s3). New guardrail G10 + 4 tests.
- **#29 T-0015**: breach runbook containment rotates the RDS master + the three app DB URLs. Drill-on-real-migrations
  deferred to a follow-up card (decision recorded in the card).
- **#30 T-0024** (security CHANGES REQUESTED 1–4 + should-fix): break-glass psql task definition (credentials via
  `secrets.valueFrom`, no log driver, exec session logging NONE, human role without secret read, PassRole only its
  roles); EventBridge rules `ENABLED_WITH_ALL_CLOUDTRAIL_MANAGEMENT_EVENTS` + Root/IAMUser rule; audit `aws:SourceArn`;
  files-bucket data events (default on). G9 extended + 4 tests; terraform test asserts.
- Merges: main → T-0034; main → T-0014 → T-0015 → T-0024 (conflicts only in guardrail script/README, resolved).

## Evidence
- `test-guardrails.sh` (bash:5.2): 13/13 on #28, 16/16 on #29, 25/25 on #30.
- `terraform fmt -check` clean; `validate` staging + production OK; `terraform test` production 4/4.
- Nothing applied; no AWS credentials used.

## HANDOFF
- Next: claude-security re-review of #30 (and a glance at #28/#29 fix commits); claude-qa re-check of #7.
- Merge order recommendation: #7 → #28 → #29 → #30; after #7 lands, the stack adds its rows to `infra/AREA.md`.
- Follow-up card proposals for claude-orch: restore drill on real migrations; psql image with RDS CA (`verify-full`);
  CI parser test that every job is in `ci-gate.needs`.
- Stopped on: nothing blocked.
