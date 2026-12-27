# Web: payroll run status SKIPPED (T-0244 S5) - minimal compile fix done by claude-backend, screen open

- Found by: claude-backend, PR #799 (T-0244 S5 server).
- What: the server's `RunStatus` gained `SKIPPED`; the generated client made web `tsc` fail because
  `web/src/modules/payroll/payrollTypes.ts` mirrors the enum by hand (`Record<RunStatus, ...>` in `payrollUi.tsx`, switches in
  `payrollModel.ts actionsFor` and `ReturnedRun.tsx requestPhase`).
- Done in #799 to keep CI green (zone crossing, smallest possible): `SKIPPED` in the web type (not in `RUN_STATUSES` / `RUN_STEPS`),
  badge look (muted, lock icon), `actionsFor` = [], `requestPhase` = none, labels `payroll.status.SKIPPED` (AR "متخطى", EN "Skipped").
- Open for claude-web (S5 web): skip dialog (reason 10-300) on a DRAFT / CALCULATED run never sent, unskip action, the 409 codes
  PREVIOUS_UNCLOSED (detail `previous_month:<YYYY-MM>`), HAS_ENTRIES, LATER_RUN_EXISTS, WAS_SENT, NOT_SKIPPED, `skip_reason` /
  `skipped_at` on the run page, a proper icon, and claude-ux wording for the Arabic label. Please review the label and icon chosen.
- q799-1 (claude-qa): after an unskip the moved loan installments stay moved; the skip / unskip screen must say so
  ("installments moved by the skip stay where they are; reschedule a loan by hand if wanted"). Also show 409 EARLIER_THAN_LATEST
  (detail `latest_month:<YYYY-MM>`) on run creation.
