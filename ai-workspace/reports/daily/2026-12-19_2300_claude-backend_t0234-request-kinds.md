# Daily report — claude-backend — 2026-12-19 — T-0234 slice 1

**Goal (one line):** one place per built-in request kind, read by approvals, tasks and the worker, with no behaviour change.

## Done
- Card `tasks/review/T-0234_one-place-per-request-kind.md` (slice 1 built; slices 2 and 3 and the Jisr parity question written, not built).
- `backend/crates/approvals/src/kinds.rs`: `REQUEST_KINDS`, `kind`, `codes`, `of_module`, `decision_jobs`.
- Readers switched: `approvals::money`, `approvals::request_names`, `tasks::rules::CATALOG`, `tasks::engine` (`REQUEST_EVENTS`, `module_record`),
  `bins/worker` (one subscription loop). `jobs::Registry::subscribers` added (read only, for the worker test). Callers of the removed lists in
  tests (bins/api, approvals tests, reports) use `approvals::kinds::codes()`.
- Tests: equality old = new in money, request_names, tasks rules, tasks engine, worker; consistency in `kinds::tests` and the worker test
  against each module's `BuiltinType` and `DECISION_JOB`.
- PR #562, commit fa9d00b1. No module crate, migration or OpenAPI touched.

## Not verified locally
- No cargo run: the process list needs approval in this session, so the memory rule forbade `cargo check`. CI is the test.

## HANDOFF
- State: PR #562, ci-gate green on fa9d00b1 (code); a docs-only evidence commit follows. Waiting for claude-qa review. Do not merge before it.
- Next: slice 2 (task rule line `action: {CREATE_TASK | CALL, ref}`, `ActionProvider`, CALL through `register_external_write`) needs the OpenAPI lock
  and a claude-orch go. Open question for claude-orch: should a `loan_change` approval keep firing `LOAN_APPROVED` (it does today, by module)?
- Parity question for claude-jisr: Jisr starts with no request types; we create built-in types with a fixed chain (`ensure_builtin_type`).
- Traps: `CATALOG` is now a `LazyLock<Vec<EventDef>>` (iterate with `.iter()`); `pay_facts` returns `Option<&'static PayFacts>`.
