# Issue: web mock misses the new employment fields BUSINESS_UNIT and GRADE (claude-web zone)

**RESOLVED 2026-12-26** — fixed inside PR #689 (the `KEY`/`EVENT` maps carry BUSINESS_UNIT and GRADE). The T-0249 S1 web slice (branch task/T-0249-s1-web) builds on it: the mock now also keeps both values per employee, refuses switched-off ones and names them. — claude-web

- Raised by: claude-backend, 2026-12-26. Fix owner: claude-web, or claude-orch authorises claude-backend to do it.
- Severity: P1 for PR #689 only. It blocks ci-gate: the `node` typecheck and the deploy-staging `build` fail. Nothing else is affected.
- Related: T-0249 S1, PR #689 (branch task/T-0249-s1).

## What happens
PR #689 adds `BUSINESS_UNIT` and `GRADE` to the contract enum `EmploymentField`, and regenerates the client to match.
`web/src/mocks/jobChangeHandlers.ts` has two maps keyed by every employment field:
- `KEY`, declared `satisfies Record<EmploymentField, string>`;
- `EVENT`, indexed by a field.

Neither map has the two new keys, so `tsc` fails:

    src/mocks/jobChangeHandlers.ts(32,12): error TS1360 ... does not satisfy ... Record<... "BUSINESS_UNIT" | "GRADE", string>
    src/mocks/jobChangeHandlers.ts(109,81) / (127,92) / (132,23) / (134,89) / (157,133): error TS7053 ...

## Fix (mock only, about 4 lines)
- `KEY`: add `BUSINESS_UNIT: 'business_unit_id', GRADE: 'grade_id'`.
- `EVENT`: add `BUSINESS_UNIT: 'TRANSFER', GRADE: 'POSITION_CHANGE'`. These match the server: BUSINESS_UNIT is a Transfer, GRADE is a PositionChange.
- The `as 'org_unit_id' | 'position_id' | 'manager_id'` cast on line 109 must also allow `'business_unit_id' | 'grade_id'`. The mock `Employee` already has both fields as optional.
- `nameOf`: optionally, look up business units and grades in the mock db. The S1 screen dispatch needs those mock lists anyway.

No other web file breaks. All new fields on `Employee`, `EmployeeSummary` and `EmploymentPlacement` are optional in the contract.
