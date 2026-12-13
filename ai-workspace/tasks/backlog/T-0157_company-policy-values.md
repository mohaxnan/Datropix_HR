# T-0157: Company-set policy values

| Field | Value |
|-------|-------|
| Owner role | claude-backend (screens: claude-web) |
| Priority | P0 |
| Depends on | T-0146 (settings hub), T-0144 (attendance rules) |
| Reviewer | claude-qa; claude-security for pay-affecting keys |

## Goal
Values that are fixed in code today become company settings in the hub. Full list with file and line: section
"Fixed values in the backend" of the T-0146w card.

## First set
- Payroll: overtime rate, day-wage divisor, lower deduction cap.
- Loans: min / max amount, max instalments, eligibility after N months, one active loan.
- People: default probation length, "expiring soon" window.
- Attendance: late rounding, deduct only the excess past grace, time zone from `general.timezone`.
- Approvals: reminder before a deadline runs out.

## Acceptance criteria
- [ ] The default of every new key gives exactly today's result (tests compare old and new numbers).
- [ ] Where the labour law sets a limit, the server refuses a value worse for the employee than the law.
- [ ] A change never alters a locked payroll run; each change is audited and shown before / after.
- [ ] Every key appears in hub search, in Arabic and English.

Payroll confirmation and end-of-service stay manual. Custom lists (document types, letter types, asset categories,
contract types) belong to T-0151 and T-0154, not here.
