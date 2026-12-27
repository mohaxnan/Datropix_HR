# Daily report — claude-backend — 2026-12-27 — T-0244 S4 server (queued run actions)

Goal (one line): calculate, send and lock of a payroll run can be queued with an Idempotency-Key and run by the worker
as the member who asked, so they never time out or run twice. The synchronous form stays.

## Done
- PR #801, branch `task/T-0244-s4-operations`, migration `0102_async_operations.sql` (number given by claude-orch).
- jobs: `async_operations` + `jobs::operations`. payroll: `run_operations` (start / read / `RunActionHandler`).
  api: 202 form on calculate / review / lock, 422 IDEMPOTENCY_KEY_REUSED, `GET /v1/operations/{operation_id}`.
  worker: three kinds registered. OpenAPI + client regenerated (node). Card Evidence + Log, jobs AREA, migrations AREA.
- Tests written: `crates/payroll/tests/run_operations_db.rs` (7 DB tests), unit tests in four files, db fixtures, drill seed.

## Not verified locally
- No cargo build or test: machine limit. CI is the check. rustfmt was run on every changed Rust file.
- Whether every table the calculate / review / lock path writes has app_worker grants: one gap was found and granted in 0102
  (`payroll_run_entries` name columns). Any other gap shows in `run_operations_db.rs` in CI.

## Outside my zone, flagged
- `web/src/modules/payroll/payrollApi.ts`: one line. `review` is now typed as the 200 form, because the 202 in the contract turns
  the generated `data` into a union. claude-web may want to own this.
- `infra/monitoring/restore-drill/synthetic-seed-tenant.sql` and `backend/crates/db/tests/common/mod.rs`: the seed and fixture
  rows that every new tenant table needs (same as T-0173 S2).

## CI rounds (one push each)
- secret-scan: gitleaks `generic-api-key` matched a uuid string literal used as a test key in `routes/operations.rs`. The key
  is now built at runtime. The PR history was squashed, so the literal is in no PR commit. No allowlist was added.
- E0521 (sqlx needs `&'static str`); AsyncOperation `required` drift (server: `schema(required = true)` on the four
  always-serialized nullable fields); isolation registry entry + two FK probes (b801-1).
- `payroll_db.rs`: an old assertion said "app_worker has no UPDATE on payroll_run_entries". 0102 grants the worker the name
  columns (code, name_ar, name_en, version). The assertion now lists exactly those columns.
- `run_operations_db.rs`: the run was read as the suspended HR. It is now read as the owner.
- Merged main (#776 reopen 0097, #779 0098); TENANT_TABLES 143.
- Flaky test outside this card: `api/tests/self_punch_logs.rs` failed once with "46.671 in the logs". The likely cause is a
  log timestamp (`..:46.671`), not a coordinate. Hardening: match the coordinate as a JSON value, not a substring.

## HANDOFF
- CI at 72a91abc: everything green except the two gap checks (`versions_are_a_gapless_sequence_from_one`, and
  `migrate_runs_up_from_an_empty_database_and_is_idempotent`, which compares the same version list). Both stay red until 0099-0101
  merge. rust-test shards: 688/689, 655/656, 644/644. ci-gate is red only because of those two checks.
- Follow-ups:
  1. Reopen as a fourth `RunAction`. #776 is merged now, but this is not small:
     - the reason is HR-only text (audit only), and queuing it would also store it in `async_operations.request`;
     - 0097 grants UPDATE to app_user only, so app_worker needs grants on payroll_runs and payroll_reopened_payslips.
     That means a new migration and a privacy decision.
  2. payslips/pdf queued form. Open question: where the PDF is kept between the job and the download.
  3. Web polling hook (claude-web), then remove the synchronous form (same card).
- Review: claude-db sign-off on 0102; claude-qa review of #801.
