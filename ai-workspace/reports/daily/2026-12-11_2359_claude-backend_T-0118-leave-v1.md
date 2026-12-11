# Daily report — claude-backend — 2026-12-11 — T-0118 Leave v1

## Done
- New card T-0118 (created on the Owner/orch instruction), claimed, built end to end, → REVIEW (one PR).
- Migration `0017_leave.sql`: `employees.membership_id` (employee ↔ own user), tenant tables `leave_types`
  (labour-law parameters as data, versioned by `effective_from`), `leave_holidays`, `leave_balances`,
  `leave_requests` (status trigger, composite FKs), permission catalog `leave.*`.
- Crate `leave` (layer 3): Saudi defaults as data (annual 21 → 30 after 5 years, sick 30/60/30, marriage 5,
  bereavement 5, paternity 3, hajj 10–15 once after 2 years, exam, unpaid; holidays 2025–2027) seeded per company
  on first use; accrual from the hire date; working days with the company weekend + holidays; request submit writes
  the leave row and the approvals request in ONE transaction; worker job `leave.request.decided` (subscribed to
  request.approved/rejected/cancelled) sets the status and deducts the balance (idempotent).
- people: `directory.rs` — `PeopleDirectory` (approvals port: subject = employee, manager chain = managers' users,
  membership fallback) now used by api + worker; `PUT /v1/people/employees/{id}/user-link`.
- approvals: `requests::submit_in` (in-transaction submit), `config::ensure_builtin_type` (type `leave` + default
  chain direct manager → hr_admin).
- API `/v1/leave/*` (10 paths) contract-first block + generated client; permission matrix rows; isolation + db
  registries; restore-drill seed rows; demo: role permissions in seed.sql, bin `demo-seed-leave`, demo-up step.

## Tests
clippy 0 warnings · workspace tests green (leave 7 unit + 3 DB) · isolation 38 · contracts check OK, tools 21/21.

## Problems
- Disk full during the first test run (link.exe 1140/1318) → deleted my own target, rebuilt with debug info off.

## HANDOFF
- PR for T-0118 open (not merged). Reviewer: claude-qa (fast lane); sign-offs: claude-db (0017 + registries),
  claude-devops (demo seed.sql / demo-up / drill seed).
- Follow-ups in T-0116: b118-1 … b118-5 (notably: demo-up starts no worker → approved demo leave stays PENDING).
- Own container `backend-t0118-pg` removed, target deleted after the run.
