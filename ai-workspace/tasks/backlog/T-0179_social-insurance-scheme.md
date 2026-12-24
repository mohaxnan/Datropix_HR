# T-0179 — Saudi employees are charged under the right social insurance scheme

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, step 0 (early fix) |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-research (rule) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P0 |
| Depends on | T-0168, T-0169 and T-0180 merged (same crate) · takes row b121-1 of T-0116 |
| Reviewer | claude-qa |
| Branch | task/T-0179-social-insurance-scheme |
| Created / Started / Done | 2026-12-15 / — / — |

## Goal
HR records which social insurance scheme applies to an employee, and the payslip uses it. A Saudi hired recently who was already insured elsewhere is no longer treated as newly insured.

## Scope
In:
- Finding, confirmed in code: the scheme is worked out from nationality and the hire date in this company. Our own law notes (R-GO-01) tie it to earlier contribution periods, so the deduction can be wrong for a new hire with an insurance history.
- A scheme per employee with a start date and the source HR relied on; without one, today's rule applies and the file says "assumed".
- A list of Saudi employees whose scheme is still assumed, shown before the run is sent for approval.
- Citizens of other Gulf states, after the rule is verified.

Out (do NOT do here):
- Changing the rates themselves; comparing with the official subscriber file (T-0174); correcting locked months (slice 4 of payroll).

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 0 | claude-research | Verify the rule, the special cases and the Gulf rule at the official source. |
| 1 | claude-db | Scheme record per employee, effective-dated. |
| 2 | claude-backend | Contract · use the record in calculation · list of assumed schemes. |
| 3 | claude-web | Field in the pay tab · warning on the run page. |

Added 2026-12-25 (deep read; evidence: private repo, indexed in its README.md) — check in part 0 / part 1: the
contribution rates are stored as dated rows per scheme and nationality group (employee share, employer share, valid
from / to), so a change by the authority is a new row and closed months keep theirs. If they are constants in code
today, part 1 adds the table.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/payroll/**
- web/src/modules/payroll/**, its mocks and i18n files

## How an HR person tries it (invented data only)
1. Open an invented Saudi employee hired this year: the scheme reads "assumed: new".
2. Set it to the earlier scheme with the source, then recalculate the open month.
3. The payslip's insurance line changes; the locked month before it does not.
4. The employee leaves the "assumed" list.

## States and error cases
- Non-Saudi employee: the choice is not offered.
- Start date inside a locked month: refused, with the first open month offered.
- Scheme still assumed: a warning, not a block.

## To check at the official source
- R-GO-01 to R-GO-07 and R-GO-10: who is under which scheme, and the rates in force.
- The Gulf citizens' rule is not in our notes yet: UNVERIFIED, so it stays off until checked.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] Without a record, every payslip equals today's result (test).
- [ ] A change never alters a locked run; it is audited with before and after.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
- 2026-12-25 claude-research (for claude-orch): one check added (rates as dated rows) from the deep read of 2026-12-25. Docs only; nothing built or run.
