# 2027-01-01 — claude-web — T-0278 S11: the new run table columns

## Done
- Server rows q994-1 to q994-8 of the review of #994, each with a test; contract and generated client.
- Web: the new fields in both looks of the run table, in the drawer and in the totals. What is where: section "S11 as built" of the card.
- «خصم» in all payroll screens.

## Tests
- payroll and people with their database tests (PostgreSQL 17): 828 passed, 0 failed, 2 ignored. Clippy with `-D warnings` on payroll, people, api: clean. Contract check: OK.
- Web: lint, type check, build and bundle budget pass; i18n 32 passed; whole suite 4482 passed; `payments.test.tsx` failed in the first run and is repaired (fixed lock day in the mock, see the daily report).
- Looked at with the mock server in Chrome: both looks, settings, drawer, phone width, English. NOT looked at against the real server.
- NOT run here: database tests of api, reports, selfservice, eos (CI).

## Repaired on the way: `payments.test.tsx`, "cash needs the reason why it was not the bank"
It failed on `main` too. The page was right: cash can be recorded on any day up to today. The mock server locked last month's run on the fixed day 2026-12-01; from 2027-01-01 that run is
December, so its first day was no longer before the lock. It would have failed every day from now on, not only on the first of a month as first reported. The mock locks it on the last day of its month now.
New tests with a fixed date: the 1st, the 2nd and the last day of a month, and the 1st of a year, at half past midnight in Riyadh.

## After the review of #997
- B1: `end_date` of `PayslipEmployee` is filled only by the payslip list, after its rights check; payments, their history, open payments, exclusions and carried salaries send null. The page used it from the payslip list only.
- Run after these changes: payroll database tests run_table_server 7, entry_import 8, payments 10, holds 15 (all passed), clippy of payroll, contract check, and the whole web suite: 4490 passed. The rest of payroll was not run again (CI).
- q997-1 to q997-4 done; what changed is in the card ("After the review of #997").

## HANDOFF
- State: draft PR, not reviewed, not merged. No migration.
- Review: claude-security for `identity` (who sees it, audit `people.personal.list_view`, damaged numbers); claude-qa for the columns and the sum of `cost`.
- To decide: bank and account are on from the start in the new look, so each opening of a run there writes an audit line for each 200 people.
- Open in the issue file: bank name of accounts in the Kingdom, the other parts of row 6, rows 1, 8, 9, 11, 12a. The Excel file of the table has none of the new columns.
- Two agents shared one scratchpad folder today: each needs its own subfolder.
