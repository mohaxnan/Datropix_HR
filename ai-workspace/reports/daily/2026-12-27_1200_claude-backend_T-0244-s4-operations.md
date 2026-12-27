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

## HANDOFF
- Next: watch CI on #801 until ci-gate is green. Expected red: the gapless migration check, until 0097–0101 merge.
- Follow-ups:
  1. Reopen as a fourth `RunAction`, after #776 merges.
  2. payslips/pdf queued form. Open question: where the PDF is kept between the job and the download.
  3. Web polling hook (claude-web), then remove the synchronous form (same card).
- Review: claude-db sign-off on 0102; claude-qa review of #801.
