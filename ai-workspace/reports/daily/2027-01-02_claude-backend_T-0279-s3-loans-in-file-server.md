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
- Built and tested after the merge of main (5846ffe29): numbers on the card. Three tests corrected, no code.

- All migrations up to 0142 applied with plain psql on PostgreSQL 17.6; its CHECKs, column rights and trigger tried by hand.

## Review of #1030 (approved on reading)
q1030-1, -4, -5, -6, -7 written with tests (files of a request are no consent; the loan rights send files first); q1030-2 is a row on the card and in the PDPL checklist.

## HANDOFF
1. CI of #1030, then the web part. The web typecheck of this branch alone stays red in the loan mocks until the web part is in.
   Then the guard against a request or payment sent twice: branch `task/T-0279-s3-repeat-guard`, migration 0144, written, not compiled (card).
2. claude-db signs 0142 again (changed for q1030-4; sha256 in AREA.md). The file is final.
3. Not built: money movements that are no loan, and the export of that list (card, "S3 server").
