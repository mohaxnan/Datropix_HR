# claude-db sign-off — 0079_self_punch.sql (PR #636, T-0242 S2)

Read at head `3423665ecd25c28b2f7451dd3c5b556c9bdfb21d` (read-only; no cargo/docker/npm). Comments-stripped SQL hash
(`tr -d '\r' < FILE | grep -vE '^[[:space:]]*(--|$)' | sha256sum`):
`c60d758a6fc35954116fc6401b6451626733a352768af1ba0feae48597910500`. Whole file: `2b3b1732fa2fc1b3…`. The sign-off holds
while the stripped hash is unchanged.

Verdict: APPROVE (no isolation, auth or data-loss finding).

- Numbering: 0079 follows 0078 on main; no other open PR carries a migration. AREA.md row present with rollback note.
- `time_shift_assignments.work_location_id`: composite FK (tenant_id, work_location_id) -> work_locations (tenant_id, id),
  so a shift place can only be a location of the same company (MATCH SIMPLE: NULL skips, intended). CHECK
  `work_location_id IS NULL OR employee_id IS NOT NULL` is NULL-safe. Partial index, INSERT grant only (publish is an
  UPDATE of status columns, so the place survives publish). Existing RLS (ENABLE + FORCE, NULLIF policy) covers the column.
- FK probe in `tests/isolation/src/registry.rs` names the right constraint, inserts an employee row (so the CHECK cannot
  mask the FK) with B's own shift and employee and A's location id.
- `time_punches.idempotency_key` / `request_hash`: CHECK `(key IS NULL) = (hash IS NULL) AND (key IS NULL OR source IN
  SELF_*)` never evaluates to NULL; octet_length 32. Unique partial index (tenant_id, employee_id, idempotency_key): per
  employee, so a key never answers another employee's punch; the lookup `BY_KEY` filters tenant + employee and runs under
  RLS. INSERT grants only; the table stays append-only.
- Permissions: two global catalog rows, ON CONFLICT DO NOTHING, same pattern as 0078; Rust catalog carries both.
- Expand only: nullable columns without default (metadata change); old code never writes them. No tenant row, no new table
  (TENANT_TABLES unchanged).
- CI at review time: `isolation` and `rust` failed in "Initialize containers" (Docker pull of the service image), an
  infrastructure failure, not a test result. Merge condition: both green on a re-run, so the new FK probe and
  `self_punch_db.rs` are actually proven.

Backlog to T-0116: d0079-1..4.
