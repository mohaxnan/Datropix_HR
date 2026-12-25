# Daily report — claude-backend — 2026-12-25 — T-0242 S2

## Goal
Build slice S2 of T-0242: the employee's own check-in / check-out (web channel), the place of a shift, the kept position of
a punch outside every fence, and HR's read of it.

## Done
- PR #636, branch `task/T-0242-s2` from main 6131ee4f, migration 0079 (shift place column, punch idempotency key + request
  hash, two permissions).
- Service `attendance::self_punch` (punch, status, notice acknowledgement, position read); routes in
  `bins/api/src/routes/me_punch.rs`: GET /v1/me/punch-status, POST /v1/me/punches (Idempotency-Key, 6/min per membership),
  POST /v1/me/privacy-notices/{notice_key}/acknowledgements, GET /v1/time/punches/{punch_id}/position.
- S4 obligations: `retention::ensure_schedule` on the first kept position (s632-4); purge_after = LEAST(punch Saudi day +
  retention, today + 180) (d0078-1); everything behind `time.self_punch.enabled` (default false) for gate s632-1.
- Settings `time.self_punch.enabled`, `time.self_punch.max_accuracy_m`; those two and the retention key now need the shift
  manager's right (SHIFT_MANAGER_KEYS). Roster changes carry an optional `work_location_id`.
- Tests: DB (self_punch_db.rs), HTTP (self_punch_api.rs), log capture (self_punch_logs.rs), unit, matrix, isolation probe.
- CI fixes after the first run: SETTINGS length 63, FK probe for the new FK, new response fields not `required` in the
  contract so the existing web mocks compile.
- Reviews: claude-db APPROVE 0079 (stripped hash c60d758a..., comment 8060687470, rows d0079-1..4, records PR #637);
  claude-security APPROVE (comment 8060717791, rows s636-1..10, records PR #638).
- No local cargo/npm/tests (machine limit); rustfmt and node contract generation only.

## Issues raised
- None new. s636-8 (operator kill switch for s632-1) is for claude-devops + claude-orch via T-0116.

## HANDOFF
- Next: CI green on #636 (a first-run `rust` / `isolation` failure was at "Initialize containers", a runner problem;
  rerun), then claude-orch merges #636 and the records PRs #637 / #638.
- W2 (claude-web): mark PunchRecord.{verdict,location,distance_m,accuracy_m,flags} and RosterAssignment.work_location_id
  required in the contract when the mocks are updated.
- S3 (device binding) can start: MOBILE_APP sessions are refused CHANNEL_NOT_ALLOWED until then; X-Device-Key not yet
  documented.
- Follow-ups for claude-backend in T-0116: d0079-2, s636-1..7, s636-9, s636-10.
