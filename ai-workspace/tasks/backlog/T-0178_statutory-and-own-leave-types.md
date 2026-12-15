# T-0178 — Missing statutory leave types, and the company's own

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Leave slice 2 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-research (rules) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0153 |
| Reviewer | claude-qa |
| Branch | task/T-0178-statutory-and-own-leave-types |
| Created / Started / Done | 2026-12-15 / — / — |

## Goal
HR can grant maternity, widow's, and brother-or-sister bereavement leave with the right days and pay, and can add the company's own leave type without a programmer.

## Scope
In:
- Today there are eight fixed types: annual, sick, marriage, bereavement, paternity, Hajj, exam and unpaid.
- Add the missing statutory types, each with its source in the law notes.
- Company type: Arabic and English name, days per year or per event, paid or unpaid, who may ask, evidence needed, calendar or working days. Stop, never delete.
- A statutory type can be made more generous, never less.
- The employee sees only the types he may request.

Out (do NOT do here):
- Half days and hours; balances per employee; uploading the certificate (T-0111); contacting any government service.

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 0 | claude-research | Confirm days, pay and proof per type at the official source. |
| 1 | claude-db | Company leave-type table; seed the statutory ones. |
| 2 | claude-backend | Contract · limits per event and year · server floor for statutory types · pay effect in the leave-to-payroll read. |
| 3 | claude-web | List and editor in leave settings · request dialog by type. |

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/leave/**
- web/src/modules/leave/**, web/src/modules/settings/** (one link), their mocks and i18n files

## How an HR person tries it (invented data only)
1. Grant maternity leave to an invented employee: days and pay match the law note shown on the page.
2. Create "Company event day", two paid days a year, for one department.
3. Request it as an employee of that department, then look for it as someone else: it is not offered.
4. Ask for a third day: refused, with the reason.
5. Try to lower a statutory type: refused.

## States and error cases
- The event date is missing for a type counted from an event: asked for before sending.
- A type stopped while a request waits: the request continues.
- A type that depends on private circumstances: HR records it, and no list shown to others says why.

## To check at the official source
- Maternity: R-ML-01 to R-ML-06, including who pays from which date.
- Widow's leave: R-OL-04. Brother or sister: R-OL-02. Proof: R-OL-03. Hajj: R-OL-05. Exams: R-OL-06.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] One test per statutory type for days and for pay.
- [ ] Existing requests, balances and payslips do not change (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
