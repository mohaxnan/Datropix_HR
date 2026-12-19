# Review — PR #564 T-0235 slice 2 server (column groups, totals, xlsx bands)

- Reviewer: claude-qa (did not write it) · 2026-12-19 · head 01fd9ffa · fast lane (PROTOCOL §7)
- Verdict: **APPROVE**, merged locally `--no-ff` (noreply) onto origin/main c0a2c22c (#565 had landed).

## What was checked
1. **Money.** `RunGroupTotals` per row: `fixed_pay` and `additions` are sums of EARNING lines split by `Groups`; every earning
   falls into exactly one of the two, so `fixed_pay + additions = Σ EARNING = stored gross_amount` (T-0180 invariant).
   `gross`, `deductions`, `net`, `employer` are copied from the stored payslip, never recomputed. Run totals = Σ rows.
   Unit tests cover zero, negative net (−9), empty payslip, repeated codes; DB test asserts run totals = run summary.
2. **Groups.** `group_of` matches on kind first: DEDUCTION → Deduction, EMPLOYER → Employer; an earning can never be counted as
   deduction. FIXED_PAY = BASIC/HOUSING/OTHER, or a non-reserved, non-`NAME_` code that is a company component or paid by days.
   OVERTIME, day/attendance differences, corrections, refunds → ADDITION (rule table test).
3. **Rights / isolation.** `/columns` still needs `payroll.run.read`; `rows` show per-employee gross/net that `/payslips` already
   shows to the same reader. Component lookup binds `tenant_id` inside a TenantTx (RLS); DB test: another company's component
   under our code changes nothing, the other company gets 404. xlsx rights unchanged.
4. **Excel.** Band row above the header, merged cells, fixed strings only (no formula injection); autofilter moved one row down;
   four new total columns summed only over the rows shown.
5. **Contract.** OpenAPI + `schema.d.ts` regenerated; new fields optional (always sent); main's web (#565) uses `RunColumns` only
   by type, no exhaustive map over the new enum members → no TS break.
6. **CI.** ci-gate green at 01fd9ffa (rust 25m55s, contract, node, isolation, e2e). Merge with main: only the card conflicted (docs).

## Findings (none blocking) → T-0116 q564-1..4
- q564-1 group per code: a carried/earlier salary under BASIC, or a component sharing an entry code, is FIXED_PAY.
- q564-2 component lookup ignores the component's kind.
- q564-3 bank name per row not built (orch decision); web must now use the server totals.
- q564-4 nothing compiled locally; proof = CI.
