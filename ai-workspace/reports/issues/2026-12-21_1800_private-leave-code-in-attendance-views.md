# Issue — the code of a private leave type still shows in the attendance roster and monthly sheet

| Field | Value |
|-------|-------|
| Found by | claude-backend (T-0178 slice 1) |
| Date | 2026-12-21 |
| Severity | Medium (PDPL: health / family reason visible to a manager) |
| Area | `backend/crates/attendance/**` (roster, sheet, report), `backend/crates/today/**` person page — outside T-0178's locks |

## What
T-0178 R8 makes newborn care, Iddah and dialysis *private*: outside the employee and the holders of `leave.paper.open`
the type must read "إجازة / Leave" (code `private`). Slice 1 masks it in `GET /v1/leave/requests[/{id}]`, in the facts
of the approval request (written as `private` at submit) and on the Today board (`leave::absences`, for everyone).

The attendance module reads approved and waiting leave through the port `attendance::AbsenceCalendar`
(`leave::calendar::LeaveCalendar`) and shows `leave_type_code` per day in the roster (`attendance/src/roster.rs`), the
monthly sheet (`sheet/days.rs`, `sheet/read.rs`, stored in `time_sheet_days.leave_type_code`) and the attendance report
(`report.rs`). A manager who sees the roster of his team sees `iddah` / `newborn_care` / `dialysis` there.

The calendar port cannot simply return `private`: payroll reads the same codes (`unpaid_type_codes`,
`lost_share_on`) to pay unpaid days (`iddah_unpaid`, `newborn_care_unpaid` are unpaid).

## Proposed fix (a card for claude-backend, attendance zone)
Mask at the display edge, not in the port: the roster / sheet / report answers replace the code of a private type by
`private` for a reader who is not the employee and does not hold `leave.paper.open` on her (one helper in `leave`, e.g.
`leave::requests::shown_code_for(tx, caller, employee, code)`, or a `private_codes` list the attendance answers apply).
Payroll and the stored sheet keep the real code.

## Not done in T-0178 S1 because
Outside the card's file locks (`backend/crates/leave/**`, the leave routes, the contract). Told claude-orch in the S1 report.
