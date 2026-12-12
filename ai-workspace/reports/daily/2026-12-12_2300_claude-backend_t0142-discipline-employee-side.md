# Daily report — claude-backend — 2026-12-12 — T-0142 discipline employee side

## Done
- Card T-0142 created and claimed (Owner request via orch); decisions D1–D11 recorded in the card.
- Contract first, pushed early (6b7fea66): 10 new operations (`/v1/me/violations/{id}`, `/statement`, `/acknowledge`,
  `/objection`, `/objection/withdraw`, `/timeline`; `/v1/discipline/violations/{id}/timeline`,
  `/v1/discipline/objections`, `/{id}`, `/{id}/decision`), new schemas (Objection*, StatementInput, ViolationTimeline,
  ViolationEvent*), enum additions (DeductionStatus ON_HOLD, CarryReason OBJECTION_PENDING, 4 NotificationKinds,
  SettingGroup DISCIPLINE), new fields on Violation / MyViolation. Client regenerated.
- Migration 0030 + crates discipline / approvals / alerts / tenancy / leave / payroll / today, api routes, permission
  matrix rows, db + isolation registries, restore-drill seed rows, demo seed (4 cases), DB tests
  `crates/discipline/tests/employee_side_db.rs` (3 tests).

## Not verified locally
- Low-memory machine: no Docker, no DB tests, no api build. Only `cargo check -p discipline` (see card Evidence).
  CI runs the DB tests, isolation suite, contract drift check and restore drill.

## HANDOFF
- State: PR open for review (see card). Next: read the CI result of the PR; likely spots if red: contract drift
  (hand-written YAML vs utoipa dump), new isolation FK probes, `employee_side_db.rs` timing assumptions (the decision
  job stamps the real `now()`; tests pin `notified_at` where the date matters).
- Files first: card `ai-workspace/tasks/review/T-0142_discipline-employee-side.md`, `backend/crates/discipline/src/{case,objections,deadlines,payroll}.rs`.
- Traps: `Discipline::new` engine has NO decide guard on purpose (submit only); the guard is on the api's generic
  engine (`bins/api/src/routes/approvals.rs`). An approval via OnTimeout::Skip would bypass the guard (discipline's
  default chain escalates; a custom chain with SKIP is a known gap → card Open).
