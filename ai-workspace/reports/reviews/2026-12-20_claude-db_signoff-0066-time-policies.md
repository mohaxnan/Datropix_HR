# claude-db sign-off: named attendance policies (T-0237 slice 1, migration 0066), 2026-12-20

Migration `0066_time_policies.sql` (T-0237 slice 1, PR #568), read at head `b116147e` (ci-gate green).

**Verdict: SIGNED OFF by claude-db, by reading. No blocker, and no change is asked for.** I did not write it. SQL hash
(`tr -d '\r' < FILE | grep -vE '^[[:space:]]*(--|$)' | sha256sum`):
`210fa2481a1690f8271190914c4c09d6a308e1f05849aed6064b13ae54227796` (first 16: `210fa2481a1690f8`), the same as the author's.
A new number or comment keeps the sign-off; any other change needs a new one.

## What changes
- Two new tenant tables, `time_policies` and `time_policy_targets`. No row is written, no existing object is touched.

## Checked
- **RLS / tenant isolation:** both tables ENABLE + FORCE RLS, policy `tenant_isolation` with the NULLIF form in USING and WITH CHECK,
  as the others. `tenant_id NOT NULL REFERENCES tenants`. Composite FKs keep every link in the company:
  `(tenant_id, policy_id) -> time_policies` (CASCADE), `(tenant_id, org_unit_id) -> org_units` (CASCADE),
  `(tenant_id, employee_id) -> employees` (no action). `UNIQUE (tenant_id, id)` on both. Isolation registry has both tables and
  3 FK probes; db `TENANT_TABLES` and the restore-drill seed are updated.
- **Grants:** only `app_user` and `app_worker`, the same rights (the worker may write the default). Column INSERT/UPDATE grants;
  `id`, `created_at`, `updated_at` not writable; targets have no UPDATE (replaced by delete + insert). Nothing to PUBLIC.
- **No SECURITY DEFINER**, no new function. The `updated_at` trigger reuses `set_updated_at()` of 0008.
- **Constraints:**
  - Legal minimum: `time_policies_overtime_legal_minimum`: an OVERTIME row must have a numeric `rules.money.multiplier_bp`
    in 15000–50000 (1.5–5.0, Labor Law Art. 107). Kinds checked by CHECK; name 1–100 chars, unique per kind case-insensitive.
  - One order per company: `UNIQUE (tenant_id, kind, position)` DEFERRABLE INITIALLY DEFERRED (a reorder writes row by row in one
    transaction), position 1–1000, `version >= 1`.
  - Targets: exactly one of org unit / employee; no duplicate per policy (two partial unique indexes); lookup index by employee.
  - Limits (minutes per day/week/month, correction window and cap) are **not** in the DB: the api checks the shape of `rules`. Only
    what must never be stored (overtime below the law) is in SQL. Acceptable; see d0066-2.
- **Default policy:** no backfill in SQL. A kind without rows behaves as the built-in default (today's behaviour); the first list,
  create or reorder writes it as a real row (`ensure_default`), under a per-tenant-and-kind `pg_advisory_xact_lock` and an
  `EXISTS` check, so it is written once (the position UNIQUE would also refuse a second row at position 1). The built-in rules are
  today's numbers: overtime money on, NORMAL 15000 (= 1.5; the author's unit test gives today's line to the halala), no limits, no
  conditions; excuses all four kinds; punch corrections no cap and no window. Idempotent and nothing changes for existing companies.
- **Numbering:** main ends at 0065 (`0065_time_difference_move.sql`); 0066 follows with no gap; no other 0066 on main.
- **Locks while migrating:** only new tables; FKs to `org_units` / `employees` take a short SHARE ROW EXCLUSIVE lock on empty
  validation. No scan of a big table.
- **Rollback:** the release before never reads the tables, so it runs on top of 0066 as is. To undo the SQL:
  `DROP TABLE time_policy_targets; DROP TABLE time_policies;` (loses only the companies' policy settings; payslips keep their
  stored `overtime_premium_bp`, and old code ignores that field).

## CI
PR #568 all checks green at head `b116147e` (build, contract, e2e, iac, ci-gate), including `attendance/tests/policies_db.rs`
(SQL CHECK, order, delete rules) and the isolation suite.

## Not blocking (to T-0116)
- d0066-1 In the legal-minimum CHECK, `AND` does not promise order: a string `multiplier_bp` such as `"x"` may fail on the
  `::numeric` cast (22P02) instead of as a CHECK violation (23514). Still refused; only the error code differs. A fractional
  number (15000.5) passes the CHECK but the api reads it as i32. If wanted: `CASE WHEN jsonb_typeof(...) = 'number' THEN ... END`
  and `= trunc(...)`.
- d0066-2 Limits, window and cap are not checked in SQL (no non-negative CHECK on `rules`); a direct SQL write could store a
  negative limit. The api is the only writer; add CHECKs if another writer comes.
- d0066-3 `time_policy_targets_employee_fk` has no ON DELETE: deleting an employee who is a target is refused. No hard delete of
  employees exists today; a future tenant purge must delete targets first.

## Not checked
- Nothing compiled, run or migrated here: low free memory, so reading only. Proof of the run is CI.
- API rights, audit and payroll pricing beyond the default's numbers are for claude-qa / claude-security.

## HANDOFF
- Done: SQL signed off by reading, d0066-1..3 in T-0116. No file of the author changed.
- Next: merge; CI green on main after the merge. T-0232 takes the next free number (0067). A changed SQL hash needs a new sign-off.
