# attendance (layer 3, module `time`) — T-0120, T-0144, T-0149

Shifts and work patterns, punches, the judged day, corrections through the `approvals` engine, the monthly summary and the
monthly attendance sheet. Migrations 0019, 0033, 0039 and 0042 (the sheet).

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
- Not here yet: payroll reading the sheet (part 3). Nothing here changes pay.

### Confirm and reopen (`sheet/confirm.rs`)
- One transaction: legal entity lock → sheet row → compute → checks → version → all days → pointer → event → notices → audit.
  The sheet's `facts_key` covers every day value and every answer; another value gives 409 `SHEET_CHANGED`.
- The confirmer must reach everyone of the sheet (403 `OUT_OF_REACH`); others read `facts_key` null.
- A confirmed sheet is shown from the stored days, never computed again.
- Reopening: refused from the pay run state SENT on, and when a difference of the month was settled. The run row is held through
  `PayrollLocks::run_state` (`NOWAIT`; 409 `PAYROLL_BUSY`). Waiting differences become VOID: their days count in the sheet again.

### Differences (`sheet/reconcile.rs`, `differences.rs`, `month_end.rs`)
- **Every writer of a fact calls `sheet::fact_changed` (or `holiday_changed`) in its own transaction**: punches, corrections, leave,
  holidays. It compares the day with what was settled last and keeps ONE waiting row per person and day, or none.
- **Every writer of a schedule calls `reconcile::refuse_confirmed_days` first** (409 `SHEET_CONFIRMED`).
- A person may move to another legal entity. A fact, a schedule change and a confirmation hold the employee rows
  (`people::directory::hold_facts_of`) before they read whose sheet it is, so a move never passes them.
- A day has one waiting difference in the whole company. Confirming is refused (409 `differences` ITEMS_OPEN) while one about a person who
  moved here waits on the other sheet. When another sheet answers for the day later, the old waiting one becomes VOID.
- People left out get their days as differences with nothing before. The days after an early closing day, and the week that ends in
  them, are judged once per version: by the daily job `sheet::run_month_end`, or when a later month is confirmed. The job has one transaction per legal entity.
- Nobody settles his own difference. `ADDED` goes to the first open later sheet of the same legal entity.
- Not a difference by themselves: a changed hire date, org unit or Ramadan date.
- `reports::month_sheet` makes the PDF and the Excel file from `sheet::export_data`.

## Ports
`AbsenceCalendar` (holidays, approved and waiting leave; implemented by `leave`) and `PayrollLocks` (implemented by `payroll`).

Tests: `cargo test -p attendance` (unit, and `tests/*_db.rs` on a real PostgreSQL).
