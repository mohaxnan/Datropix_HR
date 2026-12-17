# Review — PR #529 (T-0149 part 4b, web: payroll uses the confirmed attendance sheet)

- Reviewer: claude-qa (independent; did not write any of it) · 2026-12-17 · fast lane (PROTOCOL §7)
- Head reviewed: `731126310179521675cdc8c076ec2a3ba387705b`
- Scope: only what this PR adds on top of #525 (`4d24644b`) and #524 (`b64d4425`): commits `b893e75c`, `dcb17fb5` and the
  merge fix-ups; plus its one server change in `backend/crates/attendance/src/sheet/read.rs`.

## Verdict: **APPROVE** — no blocker

No wrong money, no rights fault, no private-data leak, no data loss, no broken build (CI on this head: node, e2e, contract,
isolation green; `rust` was still running — not seen by me).

## What was checked

1. **Server change (`read.rs` header)**: the sheet header now shows `policy.attendance_source` from the current setting; the
   minute rules stay as confirmed. Display only: `confirm.rs` stores `scope.policy`, `reconcile`/`differences` use the stored
   version policy; nothing that prices money reads `TimeSheet.policy`. Tenant-scoped (`TenantTx`), company setting, no personal
   data. Test `a_confirmed_sheet_says_where_payroll_takes_attendance_from_now` covers it.
2. **Pay texts true per source**: the three-choice table checked by hand: day 6,000/30 = 200; overtime (6,000/240) + 50 %
   × (5,000/240) = 35.4167/h → 2 h = 70.83; CONFIRMED 6,070.83, LIVE 5,800.00, NONE 6,000.00; upgrade example 5,845.83 /
   6,141.67 / 6,070.83 / 5,870.83 all consistent with the server (`attendance_month.rs`: LIVE = `live()` with settled days,
   overtime by hand; NONE = no people; CONFIRMED = `pay_month`). Sheet texts (`pay.truth/do/note`, `exclude.when`,
   `confirm.next`, `reopen.*`, step ③ "apart") follow the source; a sent run says "SENT". One imprecision → q529-1.
3. **Refusals lead to the right place**: send `ATTENDANCE_NOT_CONFIRMED` → `SheetNotConfirmed` (confirm → calculate → send, with
   the link to each open sheet, or "who confirms" without `time.attendance.read`); `ATTENDANCE_CHANGED` on send/lock →
   run marked out of date + `late.refusedSheet`; pre-check refreshes the attendance before asking. Edge → q529-2.
4. **"Both are right"**: only after the names and amounts were read for EVERY named code (otherwise hidden, with retry);
   second step repeats the names; focus moves to the title; "Back" now sits where "both" was (double click cannot send);
   `accept_repeats` is sent only from that step and the dialog lives only for that refusal. Amounts are payslip lines
   (OVERTIME, WORK_DAYS_ADDED), differences from `facts.attendance.differences`, nothing computed on the web.
   Server-side binding → q529-3.
5. **Difference direction/amount**: shown with `<Sar signed>` of the server amount in the run block, the dialog and the line
   source `difference`; no sign flips in the web.
6. **Stale texts** (whole `web/src` + `packages/i18n`, ar + en): no remaining "payroll does not read the sheet / not yet
   applied / no salary changes now / excused absence is deducted unless leave". Remaining: a code comment (q529-4) and a
   #524 text true only for CONFIRMED_SHEET (q529-5).
7. **Who sees what**: new facts are only on HR payroll pages (`PayslipPage`, `EmployeePayPanel`, run page); no `me/` file
   changed; `MyMonthSheet` lost a line (employee sees less); settings link gated by `settings.read`, sheet links by
   `time.attendance.read`; the overtime hint in `EntryDialog` is payroll-manager only.
8. **Arabic**: clear, plural forms complete (zero/one/two/few/many/other) for the new counted keys.

## Not checked by qa

- No vitest/tsc/cargo/browser run (low memory, instructed: no builds); proof = PR CI on `73112631` (node, e2e, contract,
  isolation green). `rust` still in progress when reviewed (red only for the gapless migration number per orch; this PR has no
  migration) — I did not see its result.
- The real server with this web was not tried; English texts read only by sample.

## T-0116 lines

See `q529-1..5` in `ai-workspace/tasks/backlog/T-0116_hardening-backlog.md`.
