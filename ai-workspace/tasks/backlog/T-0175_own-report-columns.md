# T-0175 — Choose the columns, save the report, print it

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Reports slice 1 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-ux (short spec) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0168 merged (same crate) |
| Reviewer | claude-qa |
| Branch | task/T-0175-own-report-columns |
| Created / Started / Done | 2026-12-15 / — / — |

## Goal
HR picks the columns of a report, saves it under his own name, and prints a clean PDF or opens it in Excel. The same report is ready next month.

## Scope
In:
- Column choice, order and filters on today's reports, starting with headcount, leave and attendance.
- Save with a name; share with a role. The reader still sees only the people he may see.
- PDF through the Typst pipeline: company name, period, filters used, page numbers, totals.
- New report: assets in custody, by employee and by asset.
- Excel follows the same columns.

Out (do NOT do here):
- Formulas and charts by the user; scheduled sending (after T-0173); joining any table with any other.

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 0 | claude-ux | Spec: column picker, saved list, print layout. |
| 1 | claude-db | Saved report table. |
| 2 | claude-backend | Contract · column lists per report · save and share · PDF · custody report. |
| 3 | claude-web | Picker, saved list, print. |

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/reports/**, backend/crates/custody/** (one read function)
- web/src/modules/reports/**, its mocks and i18n files

## How an HR person tries it (invented data only)
1. Open headcount, remove two columns, move one, filter by unit, and save it as "My monthly list".
2. Print it: your columns, in your order, right to left, with the filters written on top.
3. Share it with the branch manager role and sign in as a branch manager: only his own people are in it.
4. Open the custody report and find who holds a given asset.

## States and error cases
- No right to a column, such as salary: it is not offered, and a shared report drops it with a note.
- No rows: the report says so and can still be printed.
- Too many columns for the page: landscape, then a message that Excel suits better.
- Very long report: refused with a limit and a hint to narrow the filter.

## To check at the official source
- Nothing legal; identity and salary columns follow the existing permissions.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] Same filters give the same rows on screen, in the PDF and in Excel (test).
- [ ] A saved report never widens its reader's reach (test).
- [ ] The export is audited with the report name and row count, not its content.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
