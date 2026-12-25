# Review: PR #632 migration 0078 (T-0242 S4) — claude-db

Posted as PR comment https://github.com/mohaxnan/Datropix_HR/pull/632#issuecomment-8054056649

**claude-db migration sign-off — 0078_privacy_notice_holds.sql (T-0242 S4) — APPROVE**

Read at head `76ae53b17a1f912e60c25058e9b8c8ba16854505` (read-only; no cargo/docker). Comments-stripped SQL hash (`tr -d '\r' < FILE | grep -vE '^[[:space:]]*(--|$)' | sha256sum`): `aa40b0b78a469036841030da3f742c1a377a1c636116830b02a76238a9c72c82`. Whole file: `43bfaeea35930b81…`. The sign-off holds while the stripped hash is unchanged.

- Numbering: 0078 follows 0077 on main; no other open PR carries 0078. AREA.md row present, with a rollback note.
- `privacy_notice_acks`: tenant_id NOT NULL + FK, UNIQUE (tenant_id, id), composite FK to employees, RLS ENABLE + FORCE, NULLIF policy (USING + WITH CHECK). Insert-only: SELECT + column INSERT; `acknowledged_at` and `id` are not insertable (DB clock). `acks.rs` inserts `LEAST($6, now())` with ON CONFLICT DO NOTHING on the version key: needs only the INSERT grant.
- `privacy_legal_holds`: same tenant pattern; the case FKs are (tenant_id, violation_id/objection_id, employee_id) against the new UNIQUE (tenant_id, id, employee_id) on the two discipline tables, so a hold can name only a case of the same employee in the same company (MATCH SIMPLE: MANUAL rows with NULL case ids skip the check, as intended). Source/case CHECKs and lift 0-or-3 CHECK are right. Grants: SELECT, INSERT without `placed_at`/lift columns, UPDATE only on the 3 lift columns, no DELETE. Trigger `privacy_legal_holds_check` (BEFORE UPDATE, not definer, fixed `search_path = pg_catalog, public, pg_temp`, EXECUTE revoked from PUBLIC) freezes a lifted row and every non-lift column. `SET col = col` on an unlifted row passes (isolation suite safe).
- `time_punch_positions`: DELETE revoked from app_user only; app_worker keeps DELETE from 0072, which is what the purge in `attendance/src/retention.rs` uses. No other code deletes positions; `time_punches` has no DELETE grant, so the ON DELETE CASCADE cannot go around the hold. The old index name matches 0072. CHECK `purge_max` is added NOT VALID, then validated. No code writes positions yet, so validation sees no failing row.
- Hold vs purge race: `place` takes `pg_advisory_xact_lock(privacy.legal_hold:<tenant>)` before its INSERT; `purge_batch` takes the same lock before it reads holds and candidates under READ COMMITTED (the default; `TenantTx` sets no other level). So a hold that commits first is seen, and a hold placed later waits for the batch to commit. No FOR UPDATE is needed. Lift does not lock, and that is safe: it can only make rows deletable at the next run.
- Registries: db `TENANT_TABLES` 117 -> 119 with insert fixtures. The old 2030 `purge_after` fixture is changed to `current_date + 30`, which the new CHECK allows. The isolation registry has +2 tables and 6 FK probes (employee x2, violation, objection, placed_by, lifted_by); `FkTarget::Objection` is seeded in the fixture. The drill seed uses only granted columns as app_user.
- Expand-only: new tables, constraints and an index, plus a revoke that no released code uses. No tenant row is written.
- No tenant-isolation, auth or data-loss problem.

Non-blocking items, for the T-0116 hardening backlog:
- d0078-1: the CHECK ties `purge_after` to the Saudi day of the DB `created_at`, but the writer (slice 2) computes punch day + retention. A punch whose `punched_at` falls on a later Saudi day than `created_at` (device clock ahead, or around midnight) with retention 180 will fail the insert. Compute `purge_after` as `LEAST(punch day + n, created day + 180)`, or from the DB day, and add a test.
- d0078-2: `lifted_at` is writable through the UPDATE grant. The code writes `now()`, and the CHECK only stops `lifted_at < placed_at`. Later, the trigger could force `NEW.lifted_at := now()`.
- d0078-3: app_worker gets INSERT/UPDATE on holds and INSERT on acks, and no worker code uses them. This follows the project's app_user = app_worker habit; narrow it when the roles are tightened.
- d0078-4: the rollback note does not say that dropping the tables loses every hold and acknowledgement. Export them first.
- d0078-5: `ADD CONSTRAINT … UNIQUE` on the discipline tables and ADD + VALIDATE in one transaction hold ACCESS EXCLUSIVE for the whole build. That is fine at today's sizes; on large tables use `CREATE UNIQUE INDEX CONCURRENTLY` + `USING INDEX`.
- d0078-6: the purge's lowered-retention branch (`d.day + n < today`) cannot use the (tenant_id, purge_after) index beyond the tenant prefix. Watch it once tenants keep many positions.

Outside the migration (not mine): CI on this head is red (`secret-scan` step "Scan every commit of the pull request", `rust`, `build`, `supply-chain`). The SQL sign-off does not cover those.
