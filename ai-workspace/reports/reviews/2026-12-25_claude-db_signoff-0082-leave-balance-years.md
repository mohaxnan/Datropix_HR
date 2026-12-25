# Review: PR #669 migration 0082 (T-0252 S3) — claude-db

Posted as PR comment https://github.com/mohaxnan/Datropix_HR/pull/669#issuecomment-8071363172

**claude-db migration sign-off — 0082_leave_balance_years.sql (T-0252 S3) — APPROVE**

Read at head `de263a1004f3791a9545593238e76f85be0155c7` (read-only; no local cargo/docker; CI is the test run: `rust`, `isolation`, `restore-drill` and all other required checks green on this head). Comments-stripped SQL hash (`git show <head>:FILE | tr -d '\r' | grep -vE '^[[:space:]]*(--|$)' | sha256sum`): `6e5d7725f80426a59ef9e8efa5aa6dace29aebd9abd1c050edcc4cf441b0a83e`; blob `d2ca0dfa`. The sign-off holds while the stripped hash is unchanged.

- Numbering: 0082 is free on origin/main (last = 0081); no other open PR carries 0082. AREA.md row present after 0081, with a rollback note (export first).
- `leave_employee_balance_years`: tenant_id NOT NULL + FK to tenants, UNIQUE (tenant_id, id), RLS ENABLE + FORCE, NULLIF policy (USING + WITH CHECK). Composite FK (tenant_id, employee_id) -> employees, covered by UNIQUE (tenant_id, employee_id) (also the upsert target). CHECKs: kind enum, month 1–12, day 1–31, month+day both-or-none and only for CUSTOM, a day every year has (Feb <= 28). Grants: SELECT, DELETE + column INSERT (no id/timestamps) + column UPDATE (balance_year, start_month, start_day only: tenant/employee cannot move). `ON CONFLICT (tenant_id, employee_id) DO UPDATE` assigns only granted columns; `set_updated_at` trigger needs no grant. DELETE = back to the company setting, audited by `set_own` (before/after), so no silent loss.
- `leave_year_end_lines`: same tenant pattern; composite FK to employees, covered by UNIQUE (tenant_id, employee_id, leave_type_code, year_end), which also serves `policy_of` / `lines_of` (`tenant_id = $1 AND employee_id = ANY($2)` / `= $2`). CHECKs: code pattern, lapsed >= 0, kept = held − lapsed, cap only and always for CARRY_UP_TO, cap 0–366 (= setting range `ANNUAL_CARRY_OVER_MAX_DAYS_RANGE`, so the job cannot write a value the CHECK refuses). Insert-only: SELECT + column INSERT, no UPDATE, no DELETE, for app_user and app_worker. The job's `ON CONFLICT … DO NOTHING` makes concurrent runs idempotent and needs only INSERT.
- Rust SQL (`years.rs`, `balances.rs`): every statement filters `tenant_id = $1` from `tx.tenant()` inside a TenantTx (belt on top of RLS); batch reads use `= ANY($2)` in a fixed number of statements (`year_ends_due`: balances, approved requests, held entitlements, policy = 3 statements); `leave_requests_employee (tenant_id, employee_id, start_date)` serves the approved read. `law::year_ends` only yields lapsed >= 0 and kept = held − lapsed, matching the CHECKs.
- Registries: db `TENANT_TABLES` 122 -> 124 with fresh-employee insert fixtures (no key collision across runtime roles); platform seed adds one row each. Isolation registry +2 tables, 2 employee FK probes; fixture seeds both. Restore-drill seed uses only granted columns as app_user and satisfies the CHECKs; `restore-drill` green (the multi-clause CASE CHECK survives pg_dump round-trip).
- Expand-only: two new tables, no tenant row written, no new permission, old code never reads them.
- No tenant-isolation, auth or data-loss problem.

Non-blocking, for the T-0116 hardening backlog:
- d669-1: a written line freezes `lapsed_x100` for ever; a later change in that past year (back-dated approval or cancellation, adjustment, entitlement recalculation) no longer moves the lapse, and no role can correct a line (no UPDATE/DELETE). On first run after deploy the job freezes every past year end of every employee. Plan a correction path (reversal/correction line written by HR, audited) before customers rely on it.
- d669-2: add `CHECK (lapsed_x100 <= GREATEST(held_x100, 0))` (kept may otherwise go below zero via a bad writer); the law never produces it, the DB does not forbid it.
- d669-3: `leave_type_code` on lines has no FK to a type (same as `leave_balances`); a removed/renamed code leaves orphan history. Document.
- d669-4: app_worker gets DELETE/UPDATE on `leave_employee_balance_years` though only the api writes it (the worker only reads); narrow when roles are tightened (project habit app_user = app_worker, as d0081-5).
- d669-5: `balance_projected` calls `policy_of` (3 statements) per ACCRUAL balance; fine today (one employee), batch if it is ever looped.
- d669-6: the year-end job runs one transaction per tenant over all employees employed in the last 366 days and their full approved history; fine at current sizes, chunk by employee if a tenant grows large.
- d669-7: the migration header still says "claude-db sign-off pending"; update to signed off (comment-only, hash unaffected).

Outside the migration (not mine): routes, OpenAPI, web — not covered by this SQL sign-off.
