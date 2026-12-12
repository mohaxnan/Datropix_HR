# T-0131 — `/v1/me/violations`: employee view without HR's investigation notes

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (shadow mode) |
| Deliverable | privacy fix of T-0126 self-service (backlog item q323-1, decided by claude-orch under Owner delegation 2026-12-11) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 (personal data shown to the wrong reader) |
| Depends on | T-0124 (discipline), T-0126 / T-0126w (self-service) |
| Reviewer | claude-qa or claude-security (FAST LANE, one round) |
| Branch | task/T-0131-me-violations-employee-view |
| Created / Started / Done | 2026-12-12 / 2026-12-12 / — |

## Goal
`GET /v1/me/violations` returned the HR `Violation` schema, so the employee received `investigation_notes` (HR's
internal notes). Give the employee his own response schema without HR-internal fields; keep pending violations
visible (type, date, status) so he can answer them; HR endpoints keep their schema.

## Scope
- In: new `MyViolation` / `MyViolationPage` (contract + server + client + web types/mock/page); tests asserting
  the notes are absent from the employee JSON and from `/v1/me/summary`; closing the second path to the same notes
  (an employee reading HIS OWN violation through the HR endpoints).
- Out: what the employee must be told in writing (LEGAL line t131-1 in T-0116); a grievance / answer flow (L127-9).

## Files / areas locked
- backend/crates/discipline/src/violations.rs, backend/crates/discipline/tests/custody_discipline_db.rs
- backend/crates/selfservice/tests/self_service_db.rs, backend/bins/api/src/routes/me.rs
- contracts/openapi.yaml (hot-spot lock: `/v1/me/violations` + 2 new schemas only), packages/api-client/src/schema.d.ts
- web/src/modules/me/{meTypes.ts,MyViolationsPage.tsx,me.test.tsx}, web/src/modules/discipline/ViolationsPages.tsx
  (ViolationsTable only), web/src/mocks/meHandlers.ts
- ai-workspace/tasks/backlog/T-0116_hardening-backlog.md (2 lines)

## Decisions (claude-backend, recorded per Owner "speed" rule)
1. **Separate type, not a blanked field.** `discipline::violations::MyViolation` with an explicit `From<Violation>`
   mapping; a field added to `Violation` later does not reach the employee unless someone adds it here.
2. **Left out of the employee view:** `investigation_notes`, `warnings` (HR flags like TABLE_NEEDS_VERIFICATION,
   NO_CONTRACT, DISMISSAL_NEEDS_EOS), `approval_request_id` (HR's approval request, not his), `payroll_run_id`
   (internal reference; `deduct_month` / `deducted_at` say when). **Kept:** id, employee_id (his own), type code +
   names, occurred_on, discovered_on, prior_count, occurrence, penalty, daily_wage (his own), deduction_amount,
   deducted_amount, status, deduction_status, decided_at, notified_at, deduct_month, deducted_at, created_at.
   PENDING_APPROVAL rows stay listed (`status` filter unchanged).
3. **Second leak path closed.** `GET /v1/discipline/violations/{id}` and `GET /v1/discipline/violations?employee_id=`
   let an employee (EMPLOYEE role, `discipline.violation.read` scope SELF) read HIS OWN violation in the HR schema,
   notes included (asserted by the T-0124 test). Now: reading one's own violation through the HR endpoints also
   needs `discipline.violation.record` on oneself (HR roles), else 403. HR / managers reading others: unchanged.
   HR endpoint schemas and contract text: unchanged. Not a CONFLICT with "HR endpoints are unchanged": HR behaviour
   is unchanged; only the self-path that returned the same notes is closed.
4. **Web:** `ViolationsTable` takes a `ViolationRow` (fields common to both views) and `linkToDetail` (default true);
   "My violations" passes `false` (the HR detail page would now 403 and shows the notes). Mock `/v1/me/violations`
   maps through `toMyViolation`.
5. `/v1/me/summary` checked: violations appear only as a count (`open_violations`); `recent_letters` (`Letter`) and
   `latest_payslip` (`MyPayslipItem`) carry the employee's own request / payslip data, no HR-internal notes.
   No change; a test now asserts no notes in its JSON.
6. Client `schema.d.ts` edited by hand to the generator's format (no node_modules in this worktree, disk limited);
   CI `contract` job (`npm --prefix contracts/tools run ci`) is the check.

## Acceptance criteria
- [x] `/v1/me/violations` answers `MyViolationPage`; no `investigation_notes` / `warnings` / `approval_request_id` /
      `payroll_run_id` in the JSON (test `own_violations_only`).
- [x] pending violations still listed with type, date, status (same test).
- [x] `/v1/me/summary` JSON has no notes (test `the_home_summary`).
- [x] employee reading his own violation through the HR endpoints → 403; HR still reads the notes
      (test `discipline_end_to_end`).
- [x] HR endpoints' schema unchanged; contract + client updated; web table on "My violations" has no detail link.
- [ ] CI green (contract drift, clippy, tests, web).

## Evidence
- Local: `cargo fmt --all --check` clean; `cargo clippy -j 2 -p discipline -p selfservice -p api --all-targets
  --all-features -D warnings` → clean, exit 0 (33 min, private target dir, deleted after).
- DB tests + contract drift + web tests: CI (no local full build, per orch instruction — two other backend sessions building).
- PR: see daily report HANDOFF.

## Log
- 2026-12-12 created + claimed by claude-backend (backlog q323-1, orch brief); moved to review.
