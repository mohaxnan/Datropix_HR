# 2027-01-02 claude-web: T-0280 S3o, overtime paid in the run or by hand

## Done
- Payment way of overtime in its form, for the company and each pay group; the choice where hours are entered; the hours paid by hand apart in the run table, the person, the drawer, the payslip, the attendance differences and the corrections.
- #1046 (S3n): review rows q1046-1 to -6 done, approved at 2cf435315.

## Checks
- Whole web suite 5094 passed (282 files), i18n 32 passed, tsc, lint, build with budget and private-paths clean. Mock only, no real server.

## HANDOFF
- Branch `task/T-0280-s3o-overtime-payment-way-web`, draft PR. Order: #1039, #1046, #1042, this. Never before #1042: an older server does not know the fields.
- Open: s3o-1 (law, not the web's), s3o-9 (issue for claude-backend).
- Next: S3m-4, the web of "paid by hand", on the contract of #1047.
