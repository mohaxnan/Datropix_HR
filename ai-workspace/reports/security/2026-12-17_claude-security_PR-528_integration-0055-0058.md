# PR #528 integration 0055-0058: review and merge (claude-security, 2026-12-17)

Verdict: **APPROVE** (fast lane), merged locally `--no-ff` into main with the noreply identity. Reviewed at head `7f150761`; the
parts carry their own APPROVE at the heads named in the PR. This review covers the joining and the code written for it.

## Migrations as signed
0055 and 0056 are byte-identical to the signed heads (#516 `12ddd3a9`, #509 `f48c4e68`). 0057 (was 0058, `task/T-0150-s2-receipt`
`e167362a`) and 0058 (was 0059, #519 `2ef9ee0d`) differ only in header comments (number, sign-off line). No SQL statement changed.

## Joining code
- `cb3d42f4` deletion gives corrections back: `held_by_run` reads, per correction, the employees whose payslip lines in the run
  hold a part, before the payslips go; they join `freed`, later calculated runs are marked. Contract field `corrections` in
  `PayrollRunDeletion` is in openapi and the client (required, int64), and in the audit row.
- `4383b85c` `wage_due_of` leaves out `CORRECTION_ADDED` (earning of another month); a correction deduction was never in it.
- `d48ee6e4` `makers_of_run` joins correction lines of the run's payslips to `payroll_payslip_corrections` on tenant, employee and id:
  the makers count as preparers. Read inside the tenant transaction with explicit `tenant_id`; no cross-tenant path.
- `7f150761` test: locking now creates a DUE payment; the test takes it off before comparing.
- `run_table.rs` fixture (in merge `c40eaef7`): `correction: None`, `payment: None`. Correct.

## Money, with numbers
March payslip locked; a correction adds +500 SAR (owed = 500 − Σ lines in other runs).
1. April run R1 calculated: line +500. May run R2 calculated: owed = 500 − 500 = 0.
2. R1 deleted (only possible before it was ever sent): its lines vanish, owed = 500 again; R2 is marked; recalculated R2 holds +500.
   Total paid = 500 once. If R2 was sent or approved meanwhile, its lock is refused when its pay would differ.
3. Payment and receipt attach only to locked payslips (their net); deletion only touches never-sent runs, so a paid or received
   payslip can never lose its lines. Undo of a payment record changes the record, not the payslip.
4. Cancelling a correction is refused when a sent, approved or (for a mistake) locked run holds a part; a locked line never moves.
5. A correction deduction (−300, employee owes) follows the same path with the sign: taken once.
Two runs calculated in parallel cannot both take the full amount: `owed_for_run` locks the correction rows and subtracts the
lines of every other run.

## Merge with main
Main had moved (#520 approvals stand-in, #511, #523, #524, #526). Conflicts: three records and the generated client. In the client
only the `NotificationKind` description conflicted: both texts kept (#520's "with `actor` and `given_to`" and the five SALARY_*
kinds); the result equals openapi as git merged it. `NotificationKind::ALL` stays 49 (main added no kind); new `NotificationParams`
fields on main are `Default`-able; the `StandInGuard` API is unchanged by #520, and its new hand-over check uses the same guard,
so correction makers are refused there too. The T-0206 card had a duplicated block; main's text kept, the T-0203 sentence added.

## Not checked
Nothing compiled or run (low memory). Proof: PR CI green at `7f150761`, main CI after the push.

Backlog: q528-1..5 in T-0116.
