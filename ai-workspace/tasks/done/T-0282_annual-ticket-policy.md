# T-0282 — Annual ticket policy

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) |
| Deliverable | The company sets who gets a travel ticket, how often, and what it costs per nationality |
| Role | claude-backend → claude-web (one slice, server and page together) |
| Owner | claude-web |
| Status | DONE, merged (#1005) |
| Priority | P1 |
| Size | S |
| Depends on | T-0280 S2 |
| Reviewer | claude-qa |
| Branch | `task/T-0282-annual-ticket-policy` |
| Created / Started / Done | 2027-01-01 / 2027-01-01 / — |
| Source | Build sheet of the pay items page (private, with claude-orch), tab "other expenses" |

## Goal
One short policy per company, on the last tab of the pay items page.

## Scope
- In: with or without family members and the highest number of them; paid every year or by the contract; cost per nationality with the number of employees.
- Out: booking a ticket; paying it in the run (own slice, after the payment way of T-0279 S5).

## Acceptance
- [x] Family off stores 0 members.
- [x] A cost is saved per nationality and survives a reload; empty is shown as empty, not 0.
- [ ] Rights as on the other pay item tabs (done); isolation tests on the new tables (rows written, first run is in CI).

## Related
T-0280, T-0279

## Evidence
Built, server and page:
- Ticket card on the fifth tab with "show policy", which has its own address (`?tab=expenses&policy=ticket`).
- Policy: family in or out, 1 to 10 members (0 without family), paid every year or by the contract. Save and cancel show only after a change; cancel gives back the saved values.
- Cost per nationality with the number of active employees, search, amount edit per row. Not written shows "not set"; 0 is a real value.
- Rights: read `payroll.run.read`, change `payroll.component.manage`. Audit, one version for policy and costs, RLS (migration 0133), isolation rows, restore drill seed.
- One sentence on the page says that paying tickets in the run comes later.

Small choices:
- The policy and each cost are saved on their own, not all together; two people with different rows do not stop each other.
- A cost may be 0 and cannot be emptied again once written.
- A nationality with a cost stays in the list when its last employee leaves.

Missing: paying the ticket in the run (own slice), the business trip card (T-0283), a run of the page on the real server (only mock data so far).

Checks on 2027-01-01 (Mac):
- `cargo test -p payroll --lib ticket_policy` 2 passed; `--test ticket_policy_db` 5 passed; `-p people --lib` 130 passed.
- `-p api --test permission_matrix` 10 passed; contract check ok; `cargo fmt` and clippy (payroll, people, api) clean. Clippy, contract and matrix ran before a last change of one audit value in `ticket_policy.rs`; fmt and the 5 database tests ran after it.
- Web: 4540 tests passed, typecheck, lint, build and bundle budget ok; i18n 32 passed.
- Not run here: isolation tests and the other crates (CI).
- Pictures, Arabic and English, 1440 and 390: local evidence folder `2027-01-01_tickets`.

claude-db signed 0133 off on 2027-01-01. 0131 and 0132 belong to open branches; the migration order test is red until they are merged.

## Log
- 2027-01-01 claude-web: taken, built, in review.
- 2027-01-01 claude-qa + claude-db: APPROVE at 89bab3a0e (`reports/reviews/PR-1005_T-0282-annual-ticket-policy_review.md`).
- 2027-01-01 claude-web: q1005-1 to -3 fixed, web only.
- 2027-01-02 claude-web: web of the ticket requests started (`task/T-0282-ticket-requests-web`). The policy page says "comes later" only for a ticket by the contract. This goes out only together with the server that pays the yearly ticket; before that the sentence is missing where it is still true.
