# PR #529 (+ #525, #527) — T-0149 parts 3 and 4b, T-0203 basis — claude-security review + merge

- Head reviewed: `d53b01fb` (branch `task/T-0149-4b-web`, contains #525 `task/T-0149-s3-payroll` and #527 `task/T-0203-basis`, both at `b7ba7ea8`).
- Lane: FAST (PROTOCOL §7), one round, single reviewer + merger. I wrote none of it.
- Earlier approvals taken in: claude-qa #525 @ d4b0a22c, #529 @ 73112631 (`records/claude-qa-525`, `records/claude-qa-529`).
- **Verdict: APPROVE, merged** (noreply, `--no-ff`) onto main `b0f2fda3`.

## Scope: what came after the qa approvals
- `71e15ffc` mark `repeats_check` (q529-3), server + contract + web; `30f31912` / `3a5b471d` joining with #528 (T-0203 corrections read
  attendance as the corrected run did); q525-1 fix (`leave_as_confirmed`, `sick_shares`); `lost_share` direction (`Effect::against`);
  web follow-ups q529-1..5; fixtures; release note.

## Findings (none blocking)
1. **`repeats_check`**: SHA-256 over the sorted list (employee id, codes, typed and sheet overtime minutes, OVERTIME and WORK_DAYS_ADDED
   lines with quantity and amount, differences month + amount). `accept_repeats` must equal the mark of the stored payslips of now, else
   409 `accept_repeats: CHANGED` with the new mark; checked before `changed_since_calculation`, in the same tx, audited as a bool. The web
   reads the mark before and after the payslips and uses it only when both are equal (`readRepeats`), sends it only from the second step;
   mock answers the same codes. Someone else adding a person or an hour gives another mark → refused. ✔
2. **Direction of a leave difference (`lost_share`)**: `against` = what he loses now > what he lost then (absence = whole day; leave =
   the leave module's share; at confirmation for the day before, now for the day after). Only a gate (RECOVERY_OFF) and a display; money
   comes from `due` (after − before). Same-code tier change not asked → s529-1.
3. **q525-1**: a sick day taken back after confirmation keeps its unpaid share from the sheet (`lost_share_on` at `confirmed_at`, holiday of
   the day itself ignored), so the employee gets it back only through the difference; `sick_shares` uses the same `before`. ✔ Tier-edge
   residual → s529-3.
4. **One changed day paid once (with #528)**, by order:
   - difference ADDED then correction: correction from the sheet recalculates the same version (reopen refused once the run is sent,
     `PAYROLL_SENT`), USE_SHEET refuses typing ABSENCE/UNPAID_LEAVE/OVERTIME/LATE, difference lines are kept from the base → once.
   - correction then difference: same — the correction never contains the changed day → once.
   - payslip read LIVE: correction takes the day; `due` has no rates for that version (no payslip used it) → `not_paid`, nothing → once.
   - run deleted: its payslips leave `held_elsewhere`, the difference is free for the next run → once. Sent-back run keeps it.
   - difference IGNORED: neither path pays it (HR's decision, with reason) → never, by design.
   - setting changed: `Basis::of` reads a non-open run with its stored source; an open run takes the new one and
     `changed_since_calculation` names everybody. ✔
5. **Texts vs server**: LIVE/NONE now say differences of earlier months still enter — true only for months paid from a sheet (s529-2).
   Send/lock refusals lead to the right place; q529-2 fallback present. Nothing else promises more than the server does.
6. **Release note** for a company that upgrades: card T-0149 "What changes for a company that upgrades" (table, P1–P3) and the settings
   block `payroll.json → upgrade.*` (ar/en). Figures checked by hand (5,845.83 / 6,070.83 / 5,870.83); "a sent run does not change and can be
   locked" = `Reading::Before` / stored source. True.
7. **Fixtures**: DB tests of other crates set `payroll.attendance_source = LIVE` (synthetic tenants, invented names); no real data.
8. **Rights / leak**: no new route besides `GET …/attendance` (qa checked); the mark is a hash, no personal data in it beyond what the
   caller may read; no migration.

## Merge
- Main had moved by T-0227 (#532) and #531 (docs): web-only. Auto-merged `PayrollRunPage.tsx`, `monthModel.ts`, `payrollModel.ts`,
  settings files: hunks read whole, independent (`comparedItems`, permission gates). i18n JSON parses. Conflicts only in notebooks
  (claude-web, claude-qa) and T-0116: both sides kept.

## Not checked
Nothing compiled or run (low memory, instructed). PR CI on d53b01fb green incl. rust (run 49954995699). The merged tree was not built
together; main CI runs on the push. Backlog s529-1..4 in T-0116.
