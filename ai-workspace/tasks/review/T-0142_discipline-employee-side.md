# T-0142 — Violations: the employee side (statement, notice, objection, decision, refund, timeline)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (built locally, Owner exception #26) |
| Deliverable | discipline: Labour Law Arts. 71–72 procedure (R-DP-03, R-DP-06) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | REVIEW |
| Priority | P0 (Owner request 2026-12-12) |
| Depends on | T-0124, T-0128, T-0130, T-0131, T-0136 (merged) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); claude-db sign-off on migration 0030 |
| Branch | task/T-0142-discipline-employee-side |
| Created / Started / Done | 2026-12-12 / 2026-12-12 / — |

## Goal
A recorded violation gets the full employee side: he is notified of the charge and may submit a written
statement before the decision; the approved decision is notified and he can acknowledge it; he may file one
written objection within the legal deadline; a person with the decision permission (never himself, never the
recorder) answers it; payroll holds a penalty under objection and refunds money deducted above the new amount;
one timeline endpoint shows the case.

## Scope
- In: migration 0030, crates discipline / approvals (decide guard) / alerts (kinds) / tenancy (setting) /
  leave (holiday read) / payroll (carry reason, refund line) / today (daily scan), api routes, contract,
  demo seed, DB tests.
- Out: web screens (claude-web card), file attachments (no employee upload path exists — see decisions),
  labour-court step of Art. 72 (outside the company).

## Files / areas locked
- contracts/openapi.yaml, packages/api-client/src/** (generated)
- backend/migrations/0030_discipline_employee_side.sql (+ migrations/AREA.md row) — 0030 reserved by orch
- backend/crates/{discipline,approvals,alerts,tenancy,leave,payroll,today}/**, backend/bins/api/**, backend/bins/worker/**
- backend/crates/db/tests/common (TENANT_TABLES registry rows only), tests/isolation registry rows, infra restore-drill seed rows
- ai-workspace/tasks/active/T-0142_*, notebook, daily report

## Decisions (defaults chosen by the owner; Owner rule: decide and record)
- D1 Deadlines follow ai-workspace/knowledge/saudi-labor-rules.md R-DP-06 (Art. 72 as amended 2025): objection
  within **30 days** of the notification, official holidays not counted; the company answers within **15 days**
  (calendar days from submission — the holiday exclusion is written only for the 30-day periods). The T-0127
  research (L127-9) states the same 30 / 15 / 30 numbers: no disagreement.
- D2 "Official holidays" = the company's `leave_holidays` table (leave module, seeded with the Saudi official
  holidays on first use of leave; a company-edited list wins). Read through the new pub `leave::holidays::official_between`.
  Weekends are counted (the law excludes holidays, not weekends).
- D3 Statement window: company setting `discipline.statement_window_days` (group DISCIPLINE), default **5**
  calendar days from recording, range 1–30; frozen on the violation as `statement_due_on`. While it is open and no
  statement came, APPROVE is refused (409 STATEMENT_WINDOW_OPEN) through a new generic approvals `DecideGuard`
  hook (same pattern as T-0136's CancelGuard); REJECT is always possible. Legacy violations: no window.
- D4 Objection decision does NOT use the approvals engine: it needs a third outcome (AMENDED with an amount), and
  the engine's step timeouts can skip/approve automatically, which the card forbids (never auto-decide).
  Direct endpoint + new permission `discipline.objection.decide` (HR_ADMIN default). Refused for the employee
  concerned (403 OWN_OBJECTION_DECISION) and for the person who recorded the violation (403
  RECORDER_CANNOT_DECIDE; recorder = `recorded_by_membership_id`, legacy rows: the approvals requester).
- D5 Objection states SUBMITTED → ACCEPTED / AMENDED / REJECTED / WITHDRAWN (withdrawal by the employee while
  SUBMITTED). One objection per violation (a withdrawn one counts). APPROVED violations only, any penalty kind.
  AMENDED only for money penalties, amount strictly below the penalty amount (never increased).
- D6 Overdue: the daily today scan marks SUBMITTED objections past `answer_due_on` as unanswered
  (`unanswered_at`) and notifies the deciders + the employee (OBJECTION_UNANSWERED). Never auto-decided.
- D7 Payroll: a violation with a SUBMITTED objection is not held by a NEW calculation; it is reported as carried
  with reason OBJECTION_PENDING. A hold made before the objection stays (that run may lock it); any money then
  deducted above the decided amount becomes a refund. Refund = discipline's existing payroll input path
  (`discipline::payroll::hold_for_run` / `confirm_run`, the same way penalties enter payroll) as an ADDITION
  line DISCIPLINARY_REFUND, computed lazily (deducted − decided − refunded), held by the next calculated run,
  confirmed by its manual lock. `payroll_run_entries` were not used: they need an existing open run.
- D8 Recurrence (Art. 68 count): violations whose objection was ACCEPTED no longer count.
- D9 Attachment: no file-storage path for employee uploads exists (letters store generated PDFs only) → text only.
- D10 Timeline: events derived from the rows (no event table); never the investigation notes (HR reads them on
  GET violation). The employee timeline = same events, only his own violation (404 otherwise).
- D11 Charge notification = VIOLATION_RECORDED notification at recording (in-app, kind + ids only); the timeline
  shows CHARGE_NOTIFIED at the same instant. Decision notice = existing VIOLATION_DECIDED + `notified_at`.

## Acceptance criteria
- [ ] Contract pushed first (early commit) — `/v1/me/violations/{id}{,/statement,/acknowledge,/objection,/objection/withdraw,/timeline}`,
      `/v1/discipline/objections{,/{id},/{id}/decision}`, `/v1/discipline/violations/{id}/timeline`
- [ ] Statement + window + approve guard; decision notice + acknowledge; objection + deadline + withdraw + decide
- [ ] Payroll exclusion + refund line; recurrence ignores accepted objections; overdue scan + alerts
- [ ] Every write audited; notifications carry no text, names or amounts
- [ ] DB tests: cross-tenant isolation, employee sees only his own, self-decision refused, recorder refused,
      deadline edge (last day allowed, next day refused), payroll exclusion and refund
- [ ] Demo seed: one waiting for a statement, one inside the objection window, one open objection, one accepted

## Evidence (filled by owner before moving to review/)
- Low-memory machine (orch instruction): no Docker, no DB tests, no api build locally. Local checks, all single-job:
  - `cargo check -p discipline -p payroll -p today --tests` → Finished, 0 warnings
  - `cargo check -p api -p tenancy -p alerts -p approvals --tests` → Finished, 0 warnings
  - `cargo clippy -p discipline -p api -p approvals -p tenancy -p alerts -p payroll -p today -p leave --all-targets --all-features -- -D warnings` → Finished, clean
  - `cargo test -p discipline --lib` → 27 passed (deadlines incl. holiday edge, decision checks, statuses)
  - `cargo fmt --all` (backend + tests/isolation); `npm --prefix contracts/tools run generate` (client regenerated)
- CI runs: DB tests `crates/discipline/tests/employee_side_db.rs` (3 tests: statement window + notice + acknowledgement
  + timeline without notes + only-his-own 404s; objection deadline edge last day allowed / next refused / holiday not
  counted, recorder + self-decision refused, AMENDED never above, payroll exclusion OBJECTION_PENDING + amended
  re-pick + refund line DISCIPLINARY_REFUND confirmed by lock, accepted objection out of the recurrence count;
  unanswered scan once + alerts, never auto-decided, cross-tenant RLS + 404s, DB immutability), isolation suite
  (2 new tables, 8 FK probes, new `FkTarget::Violation`), db registry, permission matrix, contract drift, restore drill.

## Open (for T-0116 hardening, not blocking)
- t142-1 An approvals chain configured with OnTimeout SKIP on the last step could approve a penalty inside the
  statement window (the guard runs on API decisions; discipline's default chain escalates, never skips).
- t142-2 A refund held for an employee without a contract in that run has no payslip line but is confirmed by the
  lock (anomaly: NO_CONTRACT payslip) → hold refunds only for employees with a contract.
- t142-3 File attachment for objections once an employee upload path exists (D9).
- t142-4 `Objection.overdue` in the timeline path uses the server clock, not the module clock (display only).

## Log
- 2026-12-12 claude-backend: card created and claimed (Owner request via orch). Contract first (6b7fea66).
- 2026-12-13 claude-backend: implementation + tests; moved to review/.
- 2026-12-13 claude-backend (orch request): merged the web half (T-0143, PR #368 at 0979109f) and main into this branch —
  PR #370 now carries both halves. Closed two small web gaps: `Violation.decision_due_on` (Art. 69 / R-DP-04: later of
  statement day and `statement_due_on` + 30 days; APPROVE after it → 409 `request_id: DECISION_TOO_LATE`, guard) and
  `ViolationEvent.actor_membership_id` (recorder, employee, objection filer / decider; null = system or DECIDED).
  Web mocks updated for both fields. The notes-reveal audit and the rest → backlog card T-0143b.
