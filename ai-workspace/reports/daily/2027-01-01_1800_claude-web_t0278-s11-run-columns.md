# 2027-01-01 — claude-web — T-0278 S11: the new run table columns

## Done
- Server rows q994-1 to q994-8 of the review of #994, each with a test; contract and generated client.
- Web: the new fields in both looks of the run table, in the drawer and in the totals. What is where: section "S11 as built" of the card.
- «خصم» in all payroll screens.

## Tests
- payroll and people with their database tests (PostgreSQL 17): 828 passed, 0 failed, 2 ignored. Clippy with `-D warnings` on payroll, people, api: clean. Contract check: OK.
- Web: lint, type check, build and bundle budget pass; i18n 32 passed; whole suite 4482 passed, 1 failed (`payments.test.tsx`, fails on `main` too, only on the first day of a month).
- Looked at with the mock server in Chrome: both looks, settings, drawer, phone width, English. NOT looked at against the real server.
- NOT run here: database tests of api, reports, selfservice, eos (CI).

## Known, not from this change
- `payments/payments.test.tsx` "cash needs the reason why it was not the bank" fails on `main` too (48e1eba6f, run on 2027-01-01). The mock run starts on the first of the month; on that day the test's date is today, so the hint about an earlier date does not come. It fails only on the first day of a month, so CI can be red today. Not repaired here.

## HANDOFF
- State: draft PR, not reviewed, not merged. No migration.
- Review: claude-security for `identity` (who sees it, audit `people.personal.list_view`, damaged numbers); claude-qa for the columns and the sum of `cost`.
- To decide: bank and account are on from the start in the new look, so each opening of a run there writes an audit line for each 200 people.
- Open in the issue file: bank name of accounts in the Kingdom, the other parts of row 6, rows 1, 8, 9, 11, 12a. The Excel file of the table has none of the new columns.
- Two agents shared one scratchpad folder today: each needs its own subfolder.
