# attendance (layer 3, module `time`) — T-0120, T-0144, T-0149

Shifts and work patterns, punches, the judged day, corrections through the `approvals` engine, the monthly summary and the
monthly attendance sheet. Migrations 0019, 0033 and 0039 (the sheet).

| Module | What |
|--------|------|
| `shifts`, `patterns`, `book` | work patterns and who has which one on a day (temporary › standing › org unit › default) |
| `roster`, `rules` | draft → publish, my schedule; special cases (punch exemption, Ramadan hours) |
| `punches` | by hand (with an optional note) and from a CSV file; `any_punch` for payroll |
| `compute` | pure: punches + pattern + leave → one judged day, and the totals of days |
| `report` | `compute` = the days of many employees in one transaction (payroll uses it too); summary; own days |
| `corrections`, `decision` | a correction request and the worker job that applies the approval |
| `sheet` | the monthly sheet (below) |

## The judged day
- One punch is a **missing punch**: no early leave and no short hours are counted on an hours-per-day pattern (T-0149 F5).
- An hours-per-**week** pattern is judged in the month in which the week **ends** (T-0149 F4). `report::compute` therefore reads
  from the Sunday before the first day and drops those days. A week that began before the range counts only if all seven days were
  his and on such a pattern. A week with a missing punch is not judged.
- `time.late_rounding_minutes` rounds the late minutes of a day down; `ComputedDay::exact_late_minutes` keeps the exact ones.

## The monthly sheet (`sheet`, spec ux/15)
- Computed on every read; only the answers of people are stored. The sheet row is created by the first answer.
- A decision stores the facts it was based on (`days::Facts`). Facts differ → the decision no longer counts, the row is open again
  with `day_changed`, and a client that sends the old `facts_key` gets 409 `DAY_CHANGED`. Facts hold only what the row is about.
- Order of a write: permission → sheet row `FOR NO KEY UPDATE` → compute → check → store → audit, in one transaction.
  A confirmed sheet refuses every write (409 `SHEET_CONFIRMED`).
- One decision in a call answers with its own error. Several answer row by row with status 200; the good ones are kept.
- Reach: reading needs `time.attendance.read` beyond oneself; deciding `time.sheet.manage`; the manager's answer `time.sheet.review`.
  Nobody decides his own record (403 `OWN_RECORD`), except the account owner. Another company's ids give 404.
- Reasons and notes are under RLS and never in logs or in the audit log.
- Not here yet: confirm, reopen, history, differences, PDF, Excel, the employee's month (part 2b); payroll reading the sheet (part 3).

## Ports
`AbsenceCalendar` (holidays, approved and waiting leave; implemented by `leave`) and `PayrollLocks` (implemented by `payroll`).

Tests: `cargo test -p attendance` (unit, and `tests/*_db.rs` on a real PostgreSQL).
