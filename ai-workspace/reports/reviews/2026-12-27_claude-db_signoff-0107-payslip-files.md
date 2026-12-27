# claude-db sign-off: 0107 queued reopen + payslip files (PR #833, T-0244 S4 follow-ups)

- Date: 2026-12-27 · Reviewer: claude-db · Author: claude-backend (the author did not review this)
- Head: 15ccc8dccff73624b193b6a28a242afb4871a950. The file is changed by one commit only, 64e8cbca.
- Stripped sha256:
  - Team method (`sed 's/--.*$//' f | grep -v '^\s*$' | sha256sum`): 41159de45dab02ec6cdb11e7b77579a3d786615d5f25ef6adb0d460ce4a8d2db
  - Author's AREA method (`grep -v '^\s*--' f | sha256sum`, blank lines kept): e0e6595886fe8c303a0330afb9503481d326c20e0a20338aa950fa800eab849b. This equals the expected hash in the brief.
- Verdict: **APPROVE (SQL)**. No isolation, auth or data-loss blocker.
- PR comment: https://github.com/mohaxnan/Datropix_HR/pull/833#issuecomment-8113053661

## Checked
- **Grant on payroll_runs.**
  - The worker's reopen UPDATE (`reopen.rs`) writes `status`, `needs_recalculation`, `approved_at`, `locked_at`, `locked_by_membership_id` and `reopen_count`. app_worker already had all of these except `reopen_count` (0020, 0037).
  - `wps_exported_at` stays with app_user only.
  - The `reopened_at` part of the grant is not needed, because the 0097 trigger sets it and refuses other moves (d833-1).
- **payroll_payslip_files.**
  - `tenant_id` references tenants. `UNIQUE (tenant_id, id)` is there. RLS ENABLE and FORCE are both on. `tenant_isolation` uses the NULLIF form in USING and WITH CHECK.
  - Composite FKs go to async_operations, employees and files. Each target has `UNIQUE (tenant_id, id)`.
  - `run_id` has no FK, on purpose (an unsent run can be deleted). Every read is tenant-filtered.
  - SELECT, plus INSERT on 9 named columns, to app_user and app_worker. No id, no UPDATE, no DELETE, no definer.
- **Referenced rows.** No code deletes `files` or `async_operations` rows, so the FKs without ON DELETE never block a cleanup.
- **Indexes.**
  - The owner check uses `UNIQUE (tenant_id, owner_ref)`.
  - The expiry runs as one job per operation, reading in batches by operation. The list reads by operation. Both use the `(tenant_id, operation_id, employee_id)` prefix.
  - `(tenant_id, run_id)` serves lookups by run. The files FK is covered by `UNIQUE (tenant_id, file_id)`.
- **Tests.**
  - db `TENANT_TABLES` count went from 143 to 144, with a fixture and a platform seed row.
  - The `tests/isolation` registry row is there, with 3 FkProbes and the new `FkTarget::AsyncOperation` (fixture plus `probe_value`).
  - The `isolation` CI job is green on the head.
- **Restore-drill seed.** It reads async_operations (l.154), payroll_runs (l.409) and files (l.610), which the seed makes earlier.
- **AREA row.** It has Guards and Rollback.
- **Expand only.** No rows written, nothing dropped.

## Not verified
- I ran nothing locally (no cargo, as the brief says). I relied on the PR's tests and CI.
- The gapless test stays red until 0103–0106 merge.

## Backlog
d833-1..4 in `ai-workspace/tasks/backlog/T-0116_hardening-backlog.md`.
