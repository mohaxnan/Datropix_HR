# T-0213 — Settings the server accepts but nobody can change on screen

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Settings |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | S10, S20 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-web, wording by claude-ux |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | Slice 2: the Owner's answer whether a company may change end-of-service rules |
| Reviewer | claude-qa |
| Branch | task/T-0213-settings-that-are-only-readable |
| Created / Started / Done | 2026-12-16 / — / — |

## Goal
When a social insurance rate changes, HR enters the new rate with its first day, and salaries from that day use it. No programmer is needed.

## What exists today (code read at ea3cb9e2, nothing run)
- Both lists are read only on screen (`SettingsViewPages.tsx`), while the server accepts a new version (`/v1/payroll/gosi-rates`, `/v1/eos/rules`).

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | New version of the insurance rates from a date, with the source written beside it; the effect on an invented salary is shown before saving | claude-web |
| 2 | The same for end-of-service rules, only if the Owner wants it open; else the page says why it is closed | claude-web |

Out (do NOT do here):
- Changing or deleting an old version.
- Values below the law.

## Files / areas locked
- web/src/modules/settings/**, its mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Add a rate from the first of next month: this month's run does not move, next month's does.
2. Try a date inside a locked month: you are told why not.

## States and error cases
- Two versions with the same first day: refused.
- Somebody without the right sees the list and no button.

## To check at the official source
- Rates and end-of-service rules come from the official text; its link and date are written with the new version.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] A locked payslip never changes after a new version (test).
- [ ] Before building: check what the server refuses today (locked month, same day) and file what is missing as an issue.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
