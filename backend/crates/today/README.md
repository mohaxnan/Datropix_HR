# today (layer 4) — T-0119

The **Today board**: what HR and managers must act on today, built only on the public read functions of the modules
below it, plus the daily alert job. Migration `0018_today_alerts.sql`. API `/v1/today/*`.

| Module | What |
|--------|------|
| `board` | live sections: summary counters, expiring documents (30/60/90 days, by type), contract + probation ends, who is on leave today / this week, new hires + birthdays this week, headcount by legal entity and org unit |
| `alerts` | alert rows of the daily job with the reader's own read / dismissed state (`today_alert_receipts`) |
| `generate` | job `today.alerts.generate`, schedule `today.alerts.daily` 05:00 Saudi time (registered on the board's first use): writes alerts once per kind + subject + bucket, removes stale ones |
| `person` | the first page of one person's file (T-0210), `GET /v1/people/employees/{id}/overview` |

- `person`: needs `people.employee.read` like the file. Every other part needs its own module's right on this person; without it the part is
  `CLOSED` and empty, a part that cannot be read is `FAILED`, the rest stays. The tasks come through the port `PersonTasks` (the api wires it).
- Permission of the board: `today.board.read` (owner, hr_admin, hr_officer, manager). Every service checks it FIRST, then shows only
  the employees its grants cover (`people::insights::scope_of`: ALL / LEGAL_ENTITY / ORG_UNIT subtree / TEAM = the
  manager chain under the caller's own employee / SELF). Alerts about no employee (overdue approval of a non-employee
  subject) need a company-wide grant. Read / dismiss of an alert outside the scope = 403, unknown = 404.
- Reads other modules only through `people::insights`, `leave::absences`, `approvals::requests::{waiting_counts,
  overdue}`, `tenancy::{current_settings, legal_entities::names}`, `jobs::{schedule_exists, upsert_schedule}`.
- Alert buckets: documents 90 / 60 / 30 / 0 (expired), fixed-term contract end 90 / 60 / 30 / 0, probation end
  30 / 7, approval overdue 0. A lower bucket REPLACES the higher one (the user is told again).
- Birthdays are opt-in: company setting `today.show_birthdays` (default false; personal data).
- "This week" = the company week (setting `work.week_start`) that contains today.
- Alert rows carry ids, codes and dates only; names are read live.
- Tests: `cargo test -p today` (unit + `tests/today_db.rs` on a real PostgreSQL).
