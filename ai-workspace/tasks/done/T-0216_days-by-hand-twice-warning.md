# T-0216 — Warn when a day taken off by hand may be deducted twice (server)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | Findings q450-1 and q450-2 of T-0116 (review of PR #450) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0198, T-0198d (DONE) |
| Reviewer | claude-qa |
| Branch | task/T-0216-days-twice-warning |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / — |

## Goal
A deduction entered in days has no date, so it can repeat a day that absence or unpaid leave already took. HR sees that before approval
and decides. Nothing is refused and no amount changes.

## Scope
- In: two warnings of the calculation, on the payslip, in the payslip list of the run and in the run's `warning_count`.
  - `DEDUCTED_DAYS_MAY_REPEAT`: days taken off by hand, and absence, unpaid leave or wholly unpaid sick days in the same month.
  - `UNPAID_DAYS_OVER_EMPLOYMENT`: all those days together are more than the employee's days of employment in the month
    (`employed_days`, never more than the days of the month).
- Not counted: sick days paid in part (paid days). Days ADDED by hand neither warn nor offset the second warning.
- Out (do NOT do here): dates on an entry (needs a migration), any refusal, the web.

## For the web (not built here)
- **The numbers are there already, no new field.** "3 days are already not paid this month (2 absence, 1 unpaid leave)" =
  `work_days.unpaid`: one item per `reason` with `days`. Add up `ABSENCE`, `UNPAID_LEAVE` and `SICK_LEAVE` with `unpaid_bp` = 10000.
  Do not use `days_not_paid` for it: that one also has the days before joining and after leaving.
- `work_days.days_deducted` = the days taken off by hand. All of these are from the last calculation, so the sentence can be shown
  beside the days field before HR saves; with `needs_recalculation` they may be old.
- The two texts are in `packages/i18n/locales/{ar,en}/payroll.json`, `warning`: added here, claude-orch opened that folder for this PR.

## Files / areas locked
- backend/crates/payroll/** · contracts/openapi.yaml · packages/api-client/src/** (generated) ·
  packages/i18n/locales/{ar,en}/payroll.json (two texts only, opened by claude-orch)

## Acceptance criteria
- [x] Days by hand beside absence, unpaid leave or unpaid sick days: the payslip, the list and `warning_count` say so
- [x] All unpaid days together above the employment or the month: the second warning; one day less: none
- [x] Nothing is refused, no amount moves; the warning goes when the entry goes
- [x] Contract text and client in step; README of the module

## Evidence (filled by owner before moving to review/)
- Tests: `calc::tests::days_by_hand_beside_unpaid_days_are_flagged`,
  `payroll_db::days_by_hand_beside_unpaid_days_warn_and_refuse_nothing`.
- Not run locally (no cargo, no Docker in this session): the CI result of the PR is the proof.
- A run calculated before this change has the warnings only after its next calculation.

## Log
- 2026-12-16 claude-backend: card written at claude-orch's order, built, to review. No migration.
- 2026-12-16 claude-backend: CI run 49849942504 red only in `node` (a web test wants a text per warning code); texts added, main merged in.
- 2026-12-16 claude-qa: fast lane APPROVE @ d4e49afc (ci-gate green), merged --no-ff with #466; backlog q459-1..3. Review
  `reports/reviews/2026-12-16_claude-qa_PR-466-459.md`. → done.
