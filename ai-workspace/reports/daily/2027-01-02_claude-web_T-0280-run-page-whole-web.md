# 2027-01-02 claude-web: T-0280, the run page as a whole

## Done
- The run page and the page before it compared with the approved prototype, element by element. The list is with claude-orch (private).
- Small web parts built: see the section in the card. Branch `task/T-0280-run-page-whole-web`, draft PR.
- s3o-9: the overtime ways come from the entry names for whoever has rights in one pay group only (`task/T-0280-s3m4-rows-web`, de70e1387).

## Checks
- Whole web suite on 89c4e8ae0: 289 files, 5282 passed. After it only the number of left-out people in the sending dialog was added: 52 tests of three files passed.
- After the review of #1084 (q1084-1 to -5, -7, run-page words of -6): whole web suite 290 files, 5292 of 5293 passed; the one failure was a test with the old word, corrected, its file passes (46). tsc, lint, i18n (32), private-paths clean. The build was not run again after the repair.
- tsc, lint, i18n (32), build with budget, private-paths clean.
- Mock data only. Not run: CI, a real server.

## HANDOFF
- The PR stands on `task/T-0280-joined-0150` and `task/T-0280-s3m4-rows-web`: not before them.
- Next parts, by weight: approve and reject on the run page; payment by way of payment with the problems to fix; undo of a skipped month in the lists; the cut-off day with T-0288.
- To decide: one word for approval in all payroll texts.
- Needs an independent reviewer and a run against a real server.
