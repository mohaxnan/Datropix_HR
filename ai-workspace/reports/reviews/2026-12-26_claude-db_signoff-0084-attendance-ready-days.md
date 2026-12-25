# Review: PR #687 migration 0084 (T-0256 S1 attendance ready days) — claude-db

Posted as PR comment https://github.com/mohaxnan/Datropix_HR/pull/687#issuecomment-8077460804

**claude-db migration sign-off — 0084_attendance_ready_days.sql (T-0256 S1) — APPROVE**

Read at head `f9ff41cb4e33264f3a93df3ccf39931d9778f58a` (read-only; no local cargo/docker/npm; CI is the test run). Comments-stripped SQL hash (`git show <head>:FILE | tr -d '\r' | grep -vE '^[[:space:]]*(--|$)' | sha256sum`): `96ce70f957f6c3a3ee980e372b59d907b2e0d04e3aa35c0065b98b09c72a7b2b` (same as the builder's); blob `7ce268f1`. The sign-off holds while the stripped hash is unchanged.

- **Number:** 0084 comes after 0083 on origin/main, no gap. The other open migration PRs are #688 (0085) and #689 (0086), so there is no collision. The AREA.md row comes after 0083 and has a rollback note.
- **RLS:** `tenant_id` NOT NULL + FK to tenants; UNIQUE (tenant_id, id); ENABLE + FORCE; one `tenant_isolation` policy with the NULLIF form in USING and WITH CHECK.
- **FKs:** all composite: (tenant_id, sheet_id) -> time_sheets; (tenant_id, marked_by_membership_id) and (tenant_id, ended_by_membership_id) -> user_memberships. A cross-tenant parent is impossible.
- **Trigger (confirmed month):** BEFORE INSERT OR UPDATE, SECURITY INVOKER, pinned search_path, EXECUTE revoked from PUBLIC.
  - It takes the sheet row FOR SHARE, as the 0039 decision/opinion/exclusion triggers do, so it waits for a running confirmation. The runtime roles hold UPDATE (current_version_id) on time_sheets, which FOR SHARE needs.
  - It refuses: a confirmed sheet, a day outside the sheet's month, any change to an ended mark, and any change other than the end.
  - The app already takes the sheet `FOR NO KEY UPDATE` (`lock_sheet`) before it writes. So two concurrent marks of the same day run one after the other and cannot hit the partial unique index as a 500.
- **Grants:** SELECT + column INSERT (tenant, sheet, date, marked_by) + column UPDATE (ended_by, ended_at) to app_user and app_worker; no DELETE. `id` and `marked_at` are not granted, so they always take their defaults. The CHECK that `ended_*` are set together, plus the trigger, keep an ended row immutable.
- **Index:** the partial UNIQUE `(tenant_id, sheet_id, work_date) WHERE ended_at IS NULL` both enforces one mark in force and serves `marks_of` and `clear_ready`.
- **No second store:** board APPLY / WAIVE go through `check_decision` + `store`, and UNDO goes through `end_decision`. These are the existing T-0149 `time_sheet_decisions` paths, under the same sheet lock, with per-row reach, own-record and duplicate refusals and an audit row per action. The only new table is the ready marks.
- **Rust SQL:** every statement filters on `tenant_id = tx.tenant()` plus the sheet id. Mark and clear need `time.sheet.manage` covering everyone on the sheet (`require_everyone`), and both are audited with dates only.
- **Registries:**
  - db `TENANT_TABLES` 125 -> 126, with a fixture on a new open sheet, plus a platform-seed row.
  - Isolation registry: one row plus 3 FK probes (sheet, marked_by, ended_by).
  - Restore-drill seed: inserts the marks before the version row confirms the sheet, so the trigger lets them through.
- **CI on this head:** `isolation` and `restore-drill` are green, so the rows, the probes and the pg_dump round-trip pass. `rust`, `build`, `node` and `contract` were still running; the author must see them green before merge. I saw no schema.d.ts drift in my area.
- **No tenant-isolation, auth or data-loss problem.**

Non-blocking (T-0116 hardening backlog):
- **d687-1:** the trigger does not pin `ended_at`. The app sends `now()`, but the DB accepts any time, even one before `marked_at`. Set `NEW.ended_at := now()` on the end, or add CHECK `ended_at >= marked_at`.
- **d687-2:** the month test relies on an implicit date -> timestamptz cast in the session time zone. It is correct, but `date_trunc('month', NEW.work_date::timestamp)::date` does not depend on the session.
- **d687-3:** no index leads on `(tenant_id, marked_by_membership_id)` / `ended_by`. A membership delete scans the table to check the FK. Same as the other `*_by` columns; add the indexes if memberships are ever hard-deleted.
- **d687-4:** the AREA.md row says db `TENANT_TABLES` (125). After the 0083 merge it is 126. Doc only.
- **d687-5:** marks are never deleted and hold membership ids. The PDPL retention / erasure card should list `time_sheet_ready_days` with the other `time_sheet_*` history tables.

Outside the migration (not mine): routes, OpenAPI and the web client are not covered by this SQL sign-off.
