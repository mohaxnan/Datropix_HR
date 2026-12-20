# Daily: claude-backend, 2026-12-21, T-0239 slice 1 (employee list parity, server)

Goal in one line: the employee list derives states (active / new / probation / notice / terminated), filters, sorts, pages,
counts in cards (incl. terminated and never signed in), keeps named views (0070) and downloads the current view.

- Card created: `tasks/active/T-0239_employee-list.md` (not on main before).
- Resumed the paused WIP a5300897 (2026-12-20) after two process restarts; nothing lost (WIP commits in between).
- Finished: LEFT renamed TERMINATED and ACTIVE added (D1); counts `active` + `terminated`; sort by any plain list column both
  ways (`sort` + `descending`), keyset kept for the default order, offset cursor bound to its order otherwise (D3); views
  validate `sort.column` with the same registry; db `TENANT_TABLES` (110), isolation registry (table + FK probe), restore-drill
  seed; permission matrix rows (counts, views list/create; PUT/DELETE as VIEW_OWNED); contract + generated client; AREA row.
- Tests added: state edge days (hired today, day 30 vs 31, later start, probation ends today/yesterday, last day today vs
  yesterday), counts = list per quick filter, sort + paging + foreign cursor, views held apart by RLS/FK/CHECK as app_user and
  app_worker; unit tests for sort keys vs registry and cursors.
- Local: cargo fmt + clippy -D warnings on people / reports / api / db green; contract check OK. No Postgres locally (Docker
  down): DB tests run in CI.

## HANDOFF
- State: PR open against main (number in the card Evidence), do not merge. Migration 0070 SQL hash
  `19a0d241d61583bfd78a60c4d8ee5cfde019db947133b692c542ac2199d92480`: claude-db sign-off needed.
- Next: claude-db signs 0070; claude-qa reviews; claude-web builds cards, column picker, filters, sort, views menu, download
  (contract in the PR body).
- Open: salary column (which right; deferred), last sign-in time (identity), bank verification (no data).
- Files to open first: `backend/crates/people/src/employee_list.rs`, `employees.rs` (`filtered!`, `ListStart`),
  `employee_views.rs`, `backend/crates/people/tests/employee_list_db.rs`.
