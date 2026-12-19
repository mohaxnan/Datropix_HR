# claude-security review — PR #559 (T-0233c, closes s558-1)

- Head reviewed: 8e52178a (ci-gate green). Verdict: **APPROVE** (fast lane). Merged locally `--no-ff`. Static review only.
- Exploit-level detail: private repo, `reports/security/2026-12-19_PR558-T-0233b-detail.md` (s558-5 / s559 notes).

## Checked
- Loan preview (`loans::preview`): for a caller whose `PayView` does not cover the employee, `hide_pay` clears
  `installment_share_bp`, `installment_share_band`, `consent_required`, drops the INSTALLMENT_SHARE and MAX_WAGE_MULTIPLE
  lines and recomputes `eligible` from the remaining lines. `limit_bp` is `serde(skip)`.
- Reschedule preview: same lines dropped, `consent_missing` null, `ok` recomputed. `with_schedule` raises no
  wage-dependent error.
- No status code or error text in either preview varies with the amount relative to the wage: field errors come from
  `check_input` / plan bounds (policy max count, principal) only.
- Employee himself and `payroll.run.read` readers: unchanged (`Some(..)` values; the test asserts the exact share and
  both lines at every edge).
- Submit is still evaluated server-side (`request` uses the unhidden `evaluate`; the consent stamp needs
  `== Some(true)` and the employee himself).
- Scope / tenant: `resolve_employee` / `require_on_employee` run first; no new SQL; RLS unchanged.
- Web: `consent_required` / `consent_missing` null is falsy wherever read; a reader without the pay right just sees no
  consent prompt.

## s558-5 (write side) — acceptable as backlog
Needs an HR insider with on-behalf / manage rights in the same tenant, only for employees in his scope, and (request
path) a company that set `loans.max_wage_multiple`. Not cross-tenant, not anonymous. Left as P1 backlog (s559-1):
neutral refusal code, or audit + rate-limit of refused on-behalf attempts.

## Backlog (T-0116): s559-1..3
