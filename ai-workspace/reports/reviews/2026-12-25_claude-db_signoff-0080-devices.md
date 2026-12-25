# claude-db sign-off — 0080_devices.sql (PR #639, T-0242 S3)

Read at head `c443b550266fd93ffcc354b3d0e6c199ce5f5e06` (read-only; no cargo/docker/npm). Comments-stripped SQL hash
(`tr -d '\r' < FILE | grep -vE '^[[:space:]]*(--|$)' | sha256sum`):
`3cf6a1424a3e9f17f2705e27cd094afdf2d6632487fab18dbb2576bc74b267e8`. Whole file: `ee3bf91aad3a2149…`, blob `9224ad35`.
The sign-off holds while the stripped hash is unchanged.

Verdict: APPROVE (no isolation, auth or data-loss finding).
PR comment: https://github.com/mohaxnan/Datropix_HR/pull/639#issuecomment-8063044296

- Numbering: 0080 follows 0079 on main; no other open PR carries a migration. AREA.md row present with rollback note.
- `time_devices`: tenant_id NOT NULL, ENABLE + FORCE RLS, NULLIF policy (USING + WITH CHECK); composite FKs to employees,
  approval_requests, user_memberships; UNIQUE (tenant_id, id) and (tenant_id, id, employee_id); partial unique indexes
  (one ACTIVE per employee, one ACTIVE key per tenant, one PENDING per employee, one row per approval request).
  SELECT + column INSERT / UPDATE, no DELETE; identity columns never updatable. Trigger allows only the documented moves,
  freezes ended rows, sets approval_request_id once on PENDING.
- `time_punches`: composite FK (tenant_id, device_id, employee_id) -> same company AND same employee; CHECK device only on
  SELF_MOBILE; NOT VALID then VALIDATE (all existing device_id NULL).
- Code: every statement in devices/{gate,binding,manage}.rs and self_punch.rs filters tenant_id inside begin_tenant;
  decide() and release lock rows FOR UPDATE before moves; key hash never returned.
- Registries: db TENANT_TABLES 120 + seed row; isolation registry row + 4 FK probes (all FKs between tenant tables);
  fixture/sql_layer TimeDevice target; restore-drill synthetic seed.
- Expand only.
- CI: same blob at 39303777 had isolation + restore-drill green (run 51766099728); rust failed on an API test
  (device_gate_api.rs:362), not SQL. Run on c443b550 in progress at review. Merge condition: rust + isolation green on head.

Backlog to T-0116: d0080-1..6 (all class H).
