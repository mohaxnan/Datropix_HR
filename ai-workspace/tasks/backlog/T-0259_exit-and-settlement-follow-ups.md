# T-0259 — Exit and settlement follow-ups

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Exit (reference parity, capture 2026-12-24) |
| Deliverable | A fuller exit case (reasons, flags, papers, comments) and a fuller settlement (lines, states, last-period attendance gate) |
| Role | claude-research (law check, S1) → claude-backend → claude-web (claude-db for each migration) |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Size | M (3 slices) |
| Depends on | T-0152 S1 (exit case) and S2 (settlement payment record); T-0111 (files); S1 link needs T-0257 S1; S2 needs T-0149, T-0244 S6, T-0179 (social insurance), T-0203 |
| Reviewer | claude-qa (each slice) · Owner sign-off on S2 (money, PROTOCOL §7) |
| Branch | task/T-0259-<slice> |
| Created / Started / Done | 2026-12-24 / — / — |

evidence: private repo, indexed in its README.md

## Goal
This card holds what is left after T-0152: T-0152 keeps the exit path itself (S1 case, S2 payment record, S3 clearance
gate, S4 handover, S5 / S6 lists). Here the exit case gains the detail HR records, and the settlement gains the missing
lines, its full set of states and a check of the last period's attendance before it is paid.

## Slices (each slice = one PR; server first, then screen)

### S1 — exit case detail
- Sub-reasons under each of the legal exit reasons (the legal reason still decides the award). Law check first
  (claude-research, `research/`): the sub-reason list per Labor Law article; nothing offered that the check does not clear.
  The form recommends the reasons that fit the employee's contract type and who started the exit (employee / employer).
- A company exit-reason list (own words, for reports), beside the legal reason; it never changes the calculation.
- "Regrettable loss" yes / no; attachments (through the files service); comments with author and time; a link to the
  resignation request when the case came from one (T-0257 S1).

### S2 — settlement lines, states and the last-period attendance gate
- Lines added to the settlement: salary of the last (partial) month, the employee's social-insurance share for it, and
  retroactive differences still owed (from T-0203). Each line shows how it was worked out.
- States through to the end: draft → under review → approved → paid, plus "changes required" (returned by a reviewer
  with a note) and "skipped" (no settlement due, with a reason). Paid needs the payment record of T-0152 S2.
- Attendance for the settlement period (from the last closed month to the last day): its own short sheet that a named
  reviewer confirms or dismisses; the settlement cannot be approved while it is open. Same decisions as the month sheet (T-0149).
- The settlement list shows the attendance state and the accounting state per row, and exports to Excel.

### S3 — the settlement sheet shows how every figure was reached (added 2026-12-25)
- Service length: total, days not counted (with the rule that excludes them; nothing excluded that the law check of
  T-0152 has not cleared), net.
- Fixed blocks: last salary, award, leave balance, loans and custody. Each line shows its rule in words, the wage base
  used, the number of days, and a breakdown by date range where the wage or the rule changed during service.
- Eligibility with its reason: when the award is reduced or nil, the sheet names the exit reason and the article.
- Read by the leaver sheet of T-0152 S5; rule texts come from T-0251 S5 once it exists.

## Scope
- In: the three slices.
- Out (do NOT do here): exit plans and clearance tasks (T-0258); award rule sets per company (needs its own analysis
  first); leave settlement in advance (T-0205); accounting entries themselves (T-0267).

## Files / areas locked
- `backend/migrations/` (new migration per slice; number reserved by claude-orch)
- `backend/crates/eos/**`, its routes under `backend/bins/api/src/routes/`
- `backend/crates/attendance/**` (S2: the period sheet), `backend/crates/payroll/**` (S2: read of the last month and corrections)
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/eos/**`, mocks and i18n files
- `ai-workspace/research/` (S1 law check, one new file)

## Acceptance criteria
- [ ] S1: a sub-reason can be chosen only under its legal reason; the award for the case is unchanged by sub-reason, company reason and the regrettable flag (money test).
- [ ] S1: attachments are readable only by holders of the exit right within reach; comments are audited and cannot be edited by another person.
- [ ] S2: a leaver on the 12th gets a last-month line for 12 days by the company day basis, with the insurance share, and any owed retroactive difference (money tests with edge cases).
- [ ] S2: "changes required" returns the settlement to draft with the note; "skipped" needs a reason; "paid" is refused without the payment record.
- [ ] S2: approval is refused while the period attendance sheet is open; confirming or dismissing it (by the named reviewer) lets it pass.
- [ ] S3: the lines of the sheet add up to the settlement net to the halala; a wage change during service gives two date ranges on the award line; a nil award shows its reason and article (money tests).
- [ ] Existing settlement tests green without change; RLS and isolation test for each new table.
- [ ] Contract first, client regenerated, ar / en in step, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-13). Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): S3 (traceable settlement sheet) added from the deep read of 2026-12-25. Docs only; nothing built or run.
