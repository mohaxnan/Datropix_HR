# main: web test `employeePay.test.tsx` red after #827 / #832

- Found by: claude-backend (while watching PR #833), 2026-12-27.
- Owner area: claude-web (web/src/modules/payroll).
- What: CI on main at ca27fdee (run 52065076447), job `node`, fails
  `src/modules/payroll/employeePay.test.tsx > the same guard on the run page > a changed run is refused when sent, says
  why, and goes after a recalculation`: `Unable to find role="dialog" and name "Send this run for approval?"`.
- main at e11f6fde was green, so the break came with #827 (T-0244 S7 preview) or #832.
- Effect: every open PR's `node` check (merge ref) is red until fixed; PR #833 (backend only) included.
- Known flaky test: T-0116 q827-8 asks to keep the test name and log on the next failure. This is that failure (runner timing, the 1000 ms `findBy` default).
