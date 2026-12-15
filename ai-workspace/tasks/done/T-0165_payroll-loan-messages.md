# T-0165 — Clear messages when payroll and loan changes collide

| Field | Value |
|-------|-------|
| Phase | Phase 3 — Payroll / loans follow-up |
| Deliverable | Hardening b164-2 (T-0116) |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0164 (DONE, #395) |
| Reviewer | claude-qa (never the owner) |
| Branch | task/T-0165-payroll-loan-messages |
| Created / Started / Done | 2026-12-15 / 2026-12-15 / — |

## Goal
The web says in Arabic and English what happened and what to do next when payroll and a loan change
collide (409 `LOANS_CHANGED` on a run lock, 409 `PAYROLL_BUSY` / `LOCKED_MONTH` on a loan change),
instead of the generic error; after `LOANS_CHANGED` the run page shows the run's real status at once.

## Scope
- In: payroll run page lock refusal (`LOANS_CHANGED` + `employee:<code>` / `LOAN_CHANGED` details,
  also together with `PENALTIES_CHANGED`), status refresh after the refusal; loan dialogs that exist on
  the web (request, early settlement) map `PAYROLL_BUSY` / `LOCKED_MONTH` to a sentence; ar + en strings.
- Out (do NOT do here): new loan screens, payout screen, backend changes, anything else.

## Files / areas locked
- web/src/modules/payroll/PayrollRunPage.tsx, web/src/modules/payroll/payroll.test.tsx
- web/src/modules/loans/** (LoanPage, RequestLoanDialog, loansModel, loans.test)
- packages/i18n/locales/{ar,en}/{payroll,loans}.json
- ai-workspace: this card, BOARD row (orch-approved for this card), T-0116 b164-2, my notebook, daily report

## Error shapes read (backend, T-0164)
- `payroll/src/runs.rs` `loans_changed`: 409 CONFLICT, details `{field: run, code: LOANS_CHANGED}` + one
  `{field: employee:<code>, code: LOAN_CHANGED}` per employee; the run is back to CALCULATED. May come in
  the same 409 as `PENALTIES_CHANGED` (penalties first, `either_refusal`).
- `payroll/src/time_locks.rs` `busy()`: 409 CONFLICT, `{field: month, code: PAYROLL_BUSY}`; a closed month
  is now APPROVED **or** LOCKED.
- `loans/src/lifecycle.rs` `first_open_month` / `plan_reschedule`: `LOCKED_MONTH` on `from_month`.

## Decisions (sensible defaults, recorded per Owner speed rule)
- Detail codes are not top-level `ErrorCode`s, so the existing per-screen pattern is used (as T-0140's
  `PENALTIES_CHANGED`): `lockRefusalOf()` in PayrollRunPage, `payrollConflictKey()` in loansModel →
  i18n keys `payroll:lock.loansChanged`, `loans:conflict.PAYROLL_BUSY`, `loans:conflict.LOCKED_MONTH`.
  No new component or library (InlineMessage as before).
- Employee codes are shown, joined like the penalties sentence.
- Refresh: after the refusal the run is read again (`GET /v1/payroll/runs/{id}`) and put in place with
  `setData` — no loading flash, the warning and its "Recalculate now" button stay. The same refresh now
  also follows `PENALTIES_CHANGED` (it had the same stale-status gap).
- LOCKED_MONTH: the web had **no** existing sentence for it (generic error). Added one that is true for
  APPROVED and LOCKED months. The only loan-change screens that can return PAYROLL_BUSY / LOCKED_MONTH
  (postpone, reschedule, change requests, payout) are not on the web yet; the two existing loan dialogs use
  the mapping so a future screen reuses `payrollConflictKey`.

## Sentences
| Key | ar | en |
|-----|----|----|
| payroll `lock.loansChanged` | لم يُقفل المسير: تغيّر قسط سلفة بعد حساب هذا المسير، فعاد المسير إلى «محسوب». الموظفون المتأثرون: {{employees}}. أعد حساب المسير، ثم أرسله للاعتماد مرة أخرى، ثم اقفله. | Not locked: a loan installment changed after this run was calculated, so the run went back to Calculated. Employees affected: {{employees}}. Recalculate the run, send it for approval again, then lock it. |
| loans `conflict.PAYROLL_BUSY` | يجري الآن تنفيذ خطوة على مسير رواتب هذا الشهر، فلم يُحفظ شيء. انتظر لحظة ثم حاول مرة أخرى. | A payroll run for this month is being processed right now, so nothing was saved. Wait a moment, then try again. |
| loans `conflict.LOCKED_MONTH` | رواتب هذا الشهر معتمدة أو مقفلة، فلا يمكن وضع قسط فيه. اختر شهرًا لاحقًا. | This month's payroll is already approved or locked, so no installment can be placed in it. Choose a later month. |

## Acceptance criteria
- [x] Given an APPROVED run, when the lock answers 409 LOANS_CHANGED, then the dialog closes, the loan
      sentence names the employee codes, and the page shows CALCULATED actions (no Lock) without a reload.
- [x] One 409 with both PENALTIES_CHANGED and LOANS_CHANGED shows both sentences.
- [x] PAYROLL_BUSY on a loan dialog shows the "try again in a moment" sentence; LOCKED_MONTH shows the
      approved-or-locked sentence (field error on `first_month`, message otherwise).
- [x] Tests: component + unit tests in payroll.test.tsx and loans.test.tsx; i18n parity.

## Evidence (filled by owner before moving to review/)
- `npx vitest run src/modules/payroll/payroll.test.tsx src/modules/loans/loans.test.tsx` → 2 files, 26 passed.
- `packages/i18n`: `npx vitest run` → 30 passed (ar ↔ en key parity, Arabic text).
- `npx tsc -p tsconfig.json` (web) → clean. `npx eslint src/modules/payroll src/modules/loans --max-warnings=0` → clean.
- Not run (low memory, per card): full web suite, full lint, e2e, Docker, cargo.

## Log
- 2026-12-15 06:20 claude-web: card written and claimed (BOARD row + Next free ID T-0166 per orch).
- 2026-12-15 06:30 claude-web: done, tests green, moved to review.
- 2026-12-15 claude-qa: fast-lane review of #396 at ab8b9e99 → APPROVE. ci-gate green (rust, node, e2e,
  contract, isolation). Error shapes match runs.rs (`loans_changed`, `either_refusal`), time_locks.rs (`busy`),
  lifecycle.rs (`LOCKED_MONTH`). RunActions is not remounted, so the warning stays after the status refresh.
  Sentences true to the run steps (calculate → review/send → approve → lock). Other errors keep their
  messages (fall back to `failure`). Findings q396-1..5 in T-0116. Merged locally, card → done.
