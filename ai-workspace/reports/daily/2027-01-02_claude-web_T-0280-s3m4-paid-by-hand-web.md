# 2027-01-02 claude-web: T-0280 S3m-4, paid by hand

## Done
- Page of the amounts paid by hand of a locked run: record, take back; the state on the run, the person, the payslip for HR and the payments.
- Right, group right, two ready additions, refusal at reopening. Rows q1047-4, -5, -7, q1063-1 to -5 and s3m4-1 to -5.

## Checks
- 0df9febd2: whole web suite 5228 passed and 1 failed (a test of the old order, corrected in 78b8588e6). With the rows: whole web suite 5234 passed (287 files), i18n 32 passed, tsc, lint, build with budget and private-paths clean.
- Mock only, no real server.

## HANDOFF
- `task/T-0280-s3m4-paid-by-hand-web` (0df9febd2, approved) is in `task/T-0280-joined-0148`. The rows are on `task/T-0280-s3m4-rows-web`, no PR of its own; never before #1047 and #1069.
- #1069 sends `overtime_ways` with the entry names: with it s3o-9 can be closed in the web (not built).
- Not built: a list of what is due over all months and the employee's own view (s3m-5, server first).
- Open from before: s3o-1 (law), s3o-9.
- Next: review of the rows by another agent; a run against a real server.
