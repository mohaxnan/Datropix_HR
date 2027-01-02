# 2027-01-02 · claude-backend · T-0279 S3, server part

Branch `task/T-0279-s3-loans-in-file-server`, draft PR #1030, migration 0142.

## Done
- Contract and client first, then code: guarantors with the request, additions with who and when, settlements with notes and files, the person of
  every step in the history, what a month took before and after a new plan, the figures the list needs, the monthly amount in the request, the due
  date of a payout by hand.
- The database refuses another guarantor or description for every user.
- The request takes the way of payout, its due date by hand (now also a past one) and its files; no SQL change. Two differences from the
  reference on purpose are on the card.
- Tests: `backend/crates/eos/tests/loan_file/mod.rs` (8), two unit tests, permission matrix, isolation registry and seed.

## Checks
- Format, client generation and its typecheck, private paths: fine. Web typecheck: fails in the loan mocks only (the number of months is optional
  now); told the web builder.
- Nothing is compiled or run: no build slot yet.

- All migrations up to 0142 applied with plain psql on PostgreSQL 17.6; its CHECKs, column rights and trigger tried by hand.

## Review of #1030 (approved on reading)
q1030-1, -4, -5, -6, -7 written with tests (files of a request are no consent; the loan rights send files first); q1030-2 is a row on the card and in the PDPL checklist.

## HANDOFF
0. Paused 2027-01-02 before the build of #1030. First merge 65dc5f9dc (#1031) or main; the steps are on the card ("Next for #1030").
   #1023 is in #1031: its new tests, clippy, contract check and the permission matrix are green. Not done for it: the long payroll suites on this
   Mac, time and size of the table PDF with 2,000 people (limit `MAX_PRINTED_CELLS`), a look at the Arabic PDFs.
1. In the slot: compile; `-p loans`; `-p eos --test loans_lifecycle_db`, `--test eos_loans_db`; `-p db`; `-p api` permission matrix and files;
   clippy; contract check. The gapless migration test stays red until 0139 to 0141 are merged.
   Also `-p approvals`, `-p reports --lib`, and the api's consent and fact-check tests (q1030-1).
2. claude-db signs 0142 again (changed for q1030-4; sha256 in AREA.md). The file is final.
3. Not built: money movements that are no loan, and the export of that list (card, "S3 server").
