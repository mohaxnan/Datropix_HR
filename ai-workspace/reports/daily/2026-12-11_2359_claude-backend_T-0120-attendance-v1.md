# Daily report — claude-backend — 2026-12-11 — T-0120 Attendance v1

## Done
- New card T-0120 (created on the Owner/orch instruction), claimed, built end to end, → REVIEW (one PR).
- Migration `0018_time_attendance.sql`: tenant tables `time_shifts`, `time_shift_assignments`, `time_punches`
  (append-only, unique employee + instant + direction), `time_corrections` (status trigger, one PENDING per day),
  permission catalog `time.*`.
- Crate `attendance` (module `time`, layer 3): shifts (one default per company, overnight, ISO work days) and
  assignments (employee > org unit > parent unit > default); punches: manual + biometric CSV import (`csv` crate;
  header optional, `,`/`;`/TAB, IN/OUT/0/1/C-In…, errors by line + code only, scope per employee, idempotent
  re-import); pure day arithmetic (present / late beyond grace / early leave / worked / missing punch / absent /
  weekend / holiday / on leave); employee days + monthly summary computed on read up to yesterday; corrections =
  correction row + approvals request (`attendance_correction`, manager → hr_admin) in ONE transaction; worker job
  `time.correction.decided` (idempotent).
- leave: `calendar::LeaveCalendar` implements the attendance port `AbsenceCalendar` (holidays + approved leave) —
  leave depends on time, not the reverse. people directory: `employees_by_code`, `employee_codes`,
  `employees_employed_between`.
- API `/v1/time/*` (10 paths, 14 operations) contract-first block + generated client; permission matrix rows;
  isolation + db registries; restore-drill seed rows; demo: role permissions in seed.sql, bin `demo-seed-time`
  (one month of punches for the 40 employees + a pending correction), demo-up step.

## Tests
fmt clean · clippy -D warnings 0 · workspace tests green on the first run (79 binaries; attendance 16 unit + 1 DB,
leave_db +1, permission matrix 14 new cases) · isolation 38 · contracts check OK.

## Problems
- Disk at 99 % (≈5 GB free): built in the shared `C:/dev/Datropix_HR/backend/target` instead of a new target dir.

## HANDOFF
- PR for T-0120 open (not merged). Reviewer: claude-qa (fast lane); sign-offs: claude-db (0018 + registries),
  claude-devops (demo seed.sql / demo-up / drill seed).
- Follow-ups in T-0116: b120-1 … b120-5. Migration number 0018 = next free on main at push time; renumber if another
  0018 lands first.
- Own container `backend-t0120-pg` stopped after the run.
