# T-0326 — The attendance sheet of a settlement: confirmed, or left out (server)

| Field | Value |
|-------|-------|
| Phase | Phase 4 (end of service) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | ACTIVE |
| Priority | P1 |
| Depends on | T-0153 (base branch), T-0290 |
| Reviewer | not the owner: money review and SQL sign-off through claude-orch |
| Branch | task/T-0326-settlement-sheet-server, onto task/T-0153-open-leave-web |
| Created / Started / Done | 2027-01-02 / 2027-01-02 / — |

## Goal
The attendance sheet of a settlement has two ways out: confirmed, its additions and deductions count; dismissed, the settlement goes on and counts
none of them. While the company wants a sheet for every settlement, the system asks for it. All sheets stand in one list.

## Scope
- In: both ways out and what they do to the last salary; the system asks (new settlement, recalculation, drafts when the condition is turned on);
  the list; the named reviewer of a pay group; what the approver, the settlement and the receipt must know of left-out days and unpaid overtime.
- Out: the web pages (claude-web, same card); the leave settlement (`leave_needs_sheet` is saved and has no effect yet); overtime as time off (T-0237).

## Files / areas locked
- backend/crates/eos/** (sheets, list, job, settings, makers, last salary), backend/crates/payroll/src/{attendance_month,last_salary,for_settlement,pay_group_people}.rs
- backend/crates/attendance/src/{report.rs,sheet/**} (read only figures of a day), backend/crates/{approvals,reports} (two facts and their words)
- backend/bins/{api,worker}, backend/migrations/0190, contracts/openapi.yaml, packages/api-client (generated), tests/isolation/src/registry.rs (q1193-1)

## Decisions
- A dismissal keeps the digests and sums of its days. One from before 0190 has none and keeps its old meaning ("not now"): shown as NOT_ASKED.
- While the settlement is a draft a dismissal can be taken back by asking again.
- Who made the system ask (made or recalculated the settlement) does not decide the sheet; the account owner may.
- Who dismissed does not approve the settlement, the account owner excepted. Who confirmed may: it counts what was recorded.
- The dismissal stands while its digests do (q1200-4): a monthly sheet confirmed later moves nothing in this settlement, and a later change of such a
  day is a difference for nobody. The way back is to ask again while the settlement is a draft. Days a locked run counted are not said as left out.
- Nobody is advised to pay left-out overtime as an addition: "this settlement does not count it".
- Left-out overtime is never silent: an explicit yes of whoever dismisses, a warning in every state, a fact for the approver.

## Acceptance criteria
- [x] Both ways out with amounts, for live records and for confirmed sheets (`tests/last_salary_sheet`).
- [x] The system asks once: new, recalculated, drafts by the job (`tests/settlement_sheet`, `tests/settlement_sheet_list`).
- [x] The list by reach, filters and pages; another company sees nothing.
- [x] Contract, client, permission matrix, isolation.

## Evidence (filled by owner before moving to review/)
- Nothing was compiled or tested on the Mac (disk). CI run 53351616885 on d4372344e: rust, rust-test 1-4, isolation, contract, e2e, keycloak-live, restore-drill and
  supply-chain green. Only `node` is red (and `ci-gate` by it): the web types of the new contract come with #1200.
- Migration 0190 sha256 b7e55de8743df14368fe5663d8cbcc92e6447e58d776d6e926c89e9b4d714765, not signed yet.

## Known and left
- A draft does not say that it has to be calculated again after a sheet was confirmed or dismissed; the sending refuses it when an amount moved.
- Days that a confirmed monthly sheet has by now cannot be dismissed a second time after the dismissal was taken back.
- Old settlements are not calculated again: absences after the last working day taken from a monthly sheet before d4372344e stay as they were.
- Days after the closing day of a confirmed monthly sheet are not counted by the last salary (S-F2).

## Log
- 2027-01-02 claude-backend: design accepted; contract dcf3ba5d7; server 738e7a75b; first CI run 53343587286 started on it.
- 2027-01-02 claude-backend: draft PR #1199; first runs: one compile error in a test, and the web types that #1200 brings (job node). Review of #1200: q1200-3, q1200-4, `attendance_source`.
- 2027-01-02 claude-backend: CI 53345673354: clippy, contract, isolation and e2e green; three of the new tests red. One was a defect: a monthly sheet confirmed while he was employed also took the absences after his last working day. Repaired; the other two were the clock of the test.
- 2027-01-02 claude-backend: CI 53351616885 on d4372344e, all server jobs green. Ready for the money and SQL review.
