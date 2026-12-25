# Review: PR #651 migration 0081 (T-0252 S1) — claude-db

Posted as PR comment https://github.com/mohaxnan/Datropix_HR/pull/651#issuecomment-8065919136

**claude-db migration sign-off — 0081_leave_entitlements.sql (T-0252 S1) — APPROVE**

Read at head `231d32a5a8d685a653395942652c8b76cdb69fb7` (read-only; no cargo/docker; the migration is unchanged since `9a05e5a4`). Comments-stripped SQL hash (`git show <head>:FILE | tr -d '\r' | grep -vE '^[[:space:]]*(--|$)' | sha256sum`): `e3ba3e11b02c245bb04f8b657b63bb099ee89754ba794cc566616a2f7943af74` (matches the author's). Whole file: `4bb950b4091e8e02…`. The sign-off holds while the stripped hash is unchanged.

- Numbering: 0081 follows 0080 on main; no other open PR carries a 008x migration. AREA.md row present, with a rollback note.
- `leave_entitlements`: tenant_id NOT NULL + FK to tenants, UNIQUE (tenant_id, id), RLS ENABLE + FORCE, NULLIF policy (USING + WITH CHECK). CHECKs: days 21–366, upgrade pair both-or-none, upgrade > base, Art. 109 floor (start >= 5 years needs >= 30), audience only an object and only with an upgrade, default implies active. Partial UNIQUE index (tenant_id) WHERE is_default = one default per tenant; the crate clears the old default (`UPDATE … SET is_default = false … id <> $2`) in the same transaction before writing, and a concurrent second default hits the index (mapped to a field error). Grants: SELECT + column INSERT/UPDATE without id/created_at/updated_at; no DELETE.
- `leave_employee_entitlements`: same tenant pattern; composite FKs (tenant_id, employee_id) -> employees and (tenant_id, entitlement_id) -> leave_entitlements, so a row can name only an employee and an entitlement of the same company. UNIQUE (tenant_id, employee_id, effective_from) is the upsert target and also serves the employee FK / per-employee reads; extra index (tenant_id, entitlement_id) for the entitlement FK and recalculation. UPDATE grant excludes tenant_id, employee_id, effective_from (the key cannot move); the `ON CONFLICT … DO UPDATE SET entitlement_id, days_per_year, upgrade_after_years, upgrade_days, source` assigns only granted columns, and `FOR UPDATE` reads are covered by the UPDATE grant. No DELETE.
- `set_updated_at` triggers on both (function from 0008); trigger-set `updated_at` needs no column grant.
- Replacing the terms on the same date is an UPDATE in place; the old terms go to the audit line (`before`), so nothing is lost without trace.
- Registries: db `TENANT_TABLES` 120 -> 122 with insert fixtures (non-default entitlements, so no clash with the seeded default); platform seed adds one default + one holding. Isolation registry +2 tables, 2 FK probes (employee, entitlement) with `FkTarget::LeaveEntitlement` seeded in the fixture. Restore-drill seed uses only granted columns as app_user and satisfies the CHECKs (26 / 3y -> 30); `restore-drill` is green on this head.
- Expand-only: two new tables, no tenant row written, no new permission, old code never reads them.
- No tenant-isolation, auth or data-loss problem.

Non-blocking items, for the T-0116 hardening backlog:
- d0081-1: `upgrade_audience` has no size cap. 0034 caps the approvals `audience` at `octet_length(audience::text) <= 16384`; add the same CHECK here (the crate parses it as a typed `Audience`, but the DB has no limit).
- d0081-2: the audience names legal entities / org units / roles / groups by id with no FK (same as the approvals audience); an archived or removed target silently stops matching. Document or validate on read.
- d0081-3: the db `TENANT_TABLES` fixture for `leave_employee_entitlements` uses `employees LIMIT 1` + a date derived from 24 bits of md5(user id) mod 3000; the two runtime-role runs collide on (tenant, employee, date) with ~1/3000 chance per run -> a rare unique-violation flake. Derive the date from more bits or create a fresh employee in the CTE (as the isolation registry does).
- d0081-4: no DB guard that `entitlement_id` on an employee row points at an `active` entitlement, or that `effective_from` is not before the hire date; both are left to the crate. Fine while it is the only writer.
- d0081-5: app_worker gets INSERT/UPDATE on both tables; only the api writes today (the worker reads for balances). Follows the project's app_user = app_worker habit; narrow when roles are tightened.
- d0081-6: the rollback note does not say to export both tables first (dropping them loses every assignment, and balances revert to the annual type version).

Outside the migration (not mine): `rust`, `isolation`, `build` and others were still pending on this head when read; the SQL sign-off does not cover them.
