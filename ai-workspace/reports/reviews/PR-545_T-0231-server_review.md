# Review — PR #545 (T-0231 server: money that waits is named)

- Reviewer: claude-qa · 2026-12-17 · fast lane (PROTOCOL §7), one round
- Head: 066ec1d2 (ci-gate green). Reading only: no cargo, no Docker (low memory).
- Verdict: **APPROVE**, merged locally `--no-ff` with the noreply identity.

## What was checked
1. **Right and company.** `GET /v1/payroll/open-differences` and `/open-payments` call `caller.require(RUN_READ)`, as the payments list of a run
   (`payments.rs`). Every new query binds `tx.tenant().tenant_id` and runs in a `TenantTx` (RLS). Two rows in the permission matrix (HR).
   Ids of another company in filters give an empty list, nothing of theirs (q545-4).
2. **Month check.** `PayrollMonthCheck.open_differences` + sum: every open difference of earlier months of the entity, also undecided and of
   people who left; only those HR added to exactly this month and that its run has are left out. The doc of `items` still says "empty = nothing found" (q545-1).
3. **Never twice / nothing moves alone.** `due` keeps `difference.salary_month == month || passed.contains(..)` and `held_elsewhere`; a later
   chosen month is not taken by an earlier run. The list and the check only read. FINAL_SETTLEMENT is a state; the settlement only pushes the warning
   ATTENDANCE_DIFFERENCES_OPEN (no amount, warning list stays capped in `decision.rs`).
4. **#538 rules.** `held_back` reads `facts.attendance.waiting[].reason`; `deduction_limit` writes only ConsentMissing or Art93HalfWageCap
   there, mapped to CONSENT_MISSING / OVER_LIMIT.
5. **Money.** `priced()` is the old block of `due` moved without change (same policy, rates, sick shares); amounts are i64 halalas;
   `to_pay` and `to_take` are summed apart; open salaries: `net_amount > 0`, DUE and NOT_RECEIVED summed apart.
6. **Choosing the month.** `salary_month` only with ADD; must be in `open_months` (later, ≤ today, sheet not confirmed, run not closed); the
   chosen run is then held and re-checked (`closed()` → 409 MONTH_NOT_OPEN); `on_sheet` still checked.
7. **Logs.** Only fixed `query_failed` texts; the run-deletion audit adds a count.

## Backlog (T-0116)
q545-1..5.

## Not checked
Nothing compiled or run here; no database test run; real screens (web part not built yet).
