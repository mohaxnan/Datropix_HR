# PR #525 — T-0149 part 3 (payroll reads the confirmed attendance sheet) — claude-qa review

- Head reviewed: `d4b0a22ce7f21bd81f510f517c9565280b91dcf8` (branch `task/T-0149-s3-payroll`)
- Lane: FAST (PROTOCOL §7) — one round; block only on wrong money, rights fault, private data leak, data loss, broken build.
- **Verdict: APPROVE.** No blocker found. Not merged (goes to main with the integration branch, with web 4b and #527).

## What I checked (reading + hand arithmetic; nothing compiled or run here: low memory)
Files: `payroll/src/{attendance_month,attendance_difference,run_attendance,runs,calc,inputs,month,payslips}.rs`,
`attendance/src/sheet/{pay,reconcile,confirm}.rs`, `attendance/src/{report,compute}.rs`, `leave/src/{payroll,cancel}.rs`, routes, permission matrix.

Own numbers, card employee (5,000 + 1,000, 40 h / 5 days): day 200.00, hour 25.00, minute 0.4167.
- 2 h overtime = 2 × 25.00 + 2 × (5,000/30/8 = 20.83) × 50 % = 70.83 ✔. Upgrade table: 6,000 − 200 − 25 + 70.83 = 5,845.83 ✔;
  sheet + typed = 6,141.67 ✔; typed deleted = 6,070.83 ✔; LIVE = 5,870.83 ✔ (approved short absence no longer deducted, `settled()`).
- Early leave 60 min = 25.00; 8 h short = a full day; `within_the_day` caps late + early + short of one day at the day (late first) ✔.
- Absence −200 / excused absence 0 (sheet only; LIVE still −200, as the card's table says) / waived minutes 0 / approved short absence
  never deducted, from the sheet or LIVE; `Reading::Before` keeps the old result only to re-check runs sent by the release before ✔.
- Missing punch: no line exists; compute gives no late without a check-in and no early leave without a check-out ✔ costs nothing.
- NONE: no attendance numbers; leave stays the leave module's ✔.

Counted once:
- Sheet + typed overtime → `OVERTIME_TWICE` → 409 `MAY_PAY_TWICE` unless `accept_repeats` (per send call, audited in the REVIEWED
  event, so it belongs to that calculation; a run sent back must be accepted again) ✔.
- Sheet difference + typed added days → `ADDED_DAYS_MAY_REPEAT` → same gate ✔. Typed deducted days: warning only (P4; q525-3).
- Sheet + leave (`leave_as_confirmed`): unpaid leave after confirmation −1 day, unpaid leave taken back +1, new sick leave takes its tier
  off ✔ (sick leave taken back: q525-1).
- Two entities in a month: each day from the sheet of the entity that employed him (B15); both sheets must be confirmed (gate) ✔.

Differences: priced as (full month after − full month before) on the stored version's days, the version's policy and the wages kept
on the payslip that used that version; ordered by `decided_at`, so successive differences telescope to the true total (checked by hand
with two differences on one day and on two days, incl. the monthly late allowance) ✔. Sign: > 0 is an addition after the caps, < 0 a
deduction like a manual entry ✔. Held once: `held_elsewhere` (any other run's payslip), one run per entity-month (UNIQUE in 0020), a
deleted run frees it, a run sent back keeps it; two runs calculated at once are caught by the send/lock re-check and converge (q525-7) ✔.
Leave cancel on a LOCKED month is refused by `leave/src/cancel.rs`, so a paid month is never reopened through leave ✔.

Gates: send refuses NOT_CONFIRMED (open sheet) and CHANGED (other version or other source); lock refuses only when a used sheet moved
(source changes since sending ignored, P3) and puts the run back to CALCULATED, audited ✔. Runs sent/approved before the release: no
`facts.attendance` → `Reading::Before`, no used sheets → lockable as calculated ✔. Old CALCULATED runs: CONFIRMED_SHEET → outdated/409;
LIVE → `changed_since_calculation` names everybody whose pay moves ✔. `PayslipFacts.attendance` is `serde(default)` ✔.

Rights / leak: `GET /runs/{id}/attendance` needs `payroll.run.read`, tenant transaction, the same company-wide reading as the run table;
row in the permission matrix ✔. The notice to the employee has no amount, day or reason; sent once per run at lock (P8) ✔. No migration.

## Hardening (T-0116, not blocking)
q525-1 … q525-8 in `tasks/backlog/T-0116_hardening-backlog.md`. Most money-relevant: q525-1 (sick leave below full pay taken back after
the confirmation is paid in full in the run; right in total only when HR adds the difference).

## Not checked
- No cargo, Docker or node run here. PR `rust` is red only at the gapless migration test (expected). Scratch run **49942380615** on
  `29e4909f` (= head + `ci.yml` only, `git diff --stat` checked) was **still queued** when this was written: its rust result was not seen.
  isolation, node, e2e, contract green on the PR head.
- DB tests read by name only (10 in `sheet_pay_db.rs`), not run. Web part 4b not part of this review.
