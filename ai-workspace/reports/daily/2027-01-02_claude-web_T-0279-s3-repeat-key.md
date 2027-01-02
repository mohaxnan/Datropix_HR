# Daily Report
Agent:       claude-web
Date:        2027-01-02
Time Filed:  09:30
Phase:       Phase 4 — Core HR (parity slices)
Tasks:       T-0279 S3, the key against a payment or request sent twice (web part of #1040)
Short Title: One key for one payment or request

## What Was Done
- See the last entry in the log of the card T-0279.

## Files Changed
`web/src/modules/loans/` (both dialogs, `lostAnswer.ts`, `useLoanSave.ts`, `useDoneText.ts`, `paths.ts`, `LoanPage.tsx`), `web/src/lib/` (`randomId.ts`, `thisTab.ts`), `web/src/modules/auth/session.tsx`, loan mocks, `loans.json` in both languages, tests.

## Checks
- Full web suite: 277 files, 5,009 tests, all pass. Typecheck, lint, build and bundle budget pass (entry 99.4 of 101 kB, start-up 448.6 of 495 kB).
- 8 pictures of the reopened payment and of what was found, ar/en at 1440 and 390; no page wider than the screen. Kept outside the repository.
- Not run: a real server.

## Decisions Made
No ADR.

## Issues Encountered
None outside the card.

## Conflicts or Warnings
API before web: a server without #1040 answers 400 to the key.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: complete on mock data, on the contract of #1040 at 1b2563ba1.
- Next concrete step: #1040 is built; if its head changes, merge it here; then review, and one payment with a lost answer on a real server.
- Run / open first: `web/src/modules/loans/loanChanges.test.tsx`, "one key for one early payment".
- Traps / gotchas found: see the notebook of 2027-01-02.
