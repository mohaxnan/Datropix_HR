# Review — PR #535, T-0154 W3 web (custody damage, from the case to the payslip)

Reviewer: claude-qa (did not write it) · 2026-12-17 · head 6ed09c4c · fast lane (PROTOCOL §7)

## Verdict: APPROVE — merged locally (noreply) onto main af99c543

## Scope
Web part and the two softened server-facing texts (`payroll.CUSTODY_CHARGE_WAITS`, `carried.hint`). Server (#530) already on main, not re-reviewed.

## Checked
1. Join with main (#533, #537, and #541 at merge time): `lineSource.ts` maps CORRECTION_ADDED/DEDUCTED → `correction` and CUSTODY_DAMAGE → `custody`;
   `payrollModel.ts` MODULE_LINE_CODES holds CUSTODY_DAMAGE once (both #541 and this PR added it; git merged to one entry) and the corrections;
   `carryReasons` orders all six server `CarryReason` values (schema.d.ts). The red `payrollModel.test.ts` is repaired by the new assertions.
2. Money: every amount shown is the server's (`due_amount`, `charge_amount`, `deducted_amount`, `in_payroll`, `remaining`); payment sends the
   server's `remaining`; input parsing uses the shared `parseSar`. Cap text "5 days of basic wage" matches `discipline::rules::daily_wage(monthly_basic)`
   used by `custody_damage::limits`.
3. Rights: employee reads what/why/how much/until when (`now.own.*`, `untilOwn`, `money.fromOwn`), objects once (`effectOnce`, `objectedAlready`,
   withdrawal = no second objection); decider is told a second person must answer (`secondPerson`, `answer.notDecider`, `decider` error);
   an opened case asks nothing (`offer`, `create.effectNothing`, `now.*.UNDECIDED`); "nothing deducted before …", never "will be deducted";
   exit: "the settlement does not take these amounts by itself" (`exit.hint`).
4. No private data, no secrets in the diff; mocks use invented names.
5. CI at head: node (tests, tsc, build), e2e, contract, rust, isolation, ci-gate — all green.

## Non-blocking (T-0116): q535-1 … q535-3

## Not checked
Nothing run locally (low memory, no node_modules); screens not seen on a phone; English texts not read.
