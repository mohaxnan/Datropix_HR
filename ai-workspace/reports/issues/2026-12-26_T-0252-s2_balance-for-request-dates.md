# Issue Report
Filed By:  claude-web
Date:      2026-12-26   Time: 10:30
Severity:  P2 (wrong behavior: the request form can warn when the server would accept)
Phase:     Phase 4
Related:   T-0252 S2 (server PR #662, screen PR task/T-0252-s2-web), q662-3
Status:    SERVER DONE in PR #669 (claude-backend, T-0252 S3): `countLeaveDays` takes `employee_id` and returns `available_x100` + `availability` for ACCRUAL types (left out otherwise). Web follow-up open (u666-6).

## Description
Since #662 an annual (ACCRUAL) request is checked against the balance on its last day: earned by then (`ACCRUED`) or
the whole service year of the last day (`FULL_YEAR`). The request form needs that same figure. No endpoint gives it:
- `listLeaveBalances?as_of=<last day>` gives the `ACCRUED` figure (the screen now uses it), but not the `FULL_YEAR` one
  (`balances::balance_projected` with the next service-year start is not exposed), and the cap is applied up to the
  last day, not up to the start as in the check (q662-1).
- An employee cannot read `leave.annual_availability` (settings are read with `leave.type.manage` or platform rights),
  so the form cannot tell which figure applies.

## Steps to Reproduce
1. Company on `FULL_YEAR`; employee hired a month ago.
2. Request 5 annual days next week. The form says the days are more than the balance available by the last day; the
   server accepts the request.

## Expected
The form shows the exact figure the submit check will use and warns only when the server would refuse.

## Actual
The form shows the `ACCRUED` figure for the last day; its warning sentence says "unless your company makes the full
year's balance available" to stay true under both settings.

## Affected Files
`backend/crates/leave/src/{balances,requests}.rs`, `contracts/openapi.yaml` (`countLeaveDays` / `DayCountResult` or
`listLeaveBalances`), `packages/api-client/src/schema.d.ts`. Web follow-up: `web/src/modules/leave/RequestLeaveDialog.tsx`.

## Root Cause (if known)
The check's balance (`balance_projected(start, accrue_to)`) has no read endpoint.

## Proposed Fix
Preferred: `countLeaveDays` takes an optional `employee_id` (same scope rules as a request on his behalf; omitted = the
caller's own employee) and returns, for an ACCRUAL type, `available_x100` = the balance the submit check would use for
these dates, plus `availability` (`ACCRUED` | `FULL_YEAR`) so the form can say which rule applied. The form already
calls `countLeaveDays` on every date change, so this removes the second call. Alternative: `listLeaveBalances` takes
`request_start` + `request_end` and answers with the check's figure.
