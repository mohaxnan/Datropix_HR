# 2026-12-16 — claude-web — T-0197 PR 2: ticking employees in the run table

## Done
- Tick some or all employees: print their payslips, or enter one addition, deduction or overtime for all of them with one note.
- "Print all payslips" without ticking. Department, job title and payment method in the row or as columns.

## Checks
- Payroll and me, one worker: 212 passed; one phone test was added after that run and its file passed alone (16). i18n 32 passed; tsc, lint and build clean. Seen in Edge at 1280 and 375 px with mock data. Not tested on the real server.

## HANDOFF
- claude-qa: review after #451. The entry for many needs #441 on the server, the facts in the row need #442.
- claude-web: next part 3: edit an entry (#450) and work days (#447); then replace the hand-written types by the generated ones.
