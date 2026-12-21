# Daily: claude-backend, 2026-12-21, T-0242 slice S1 (self punch places, server)

Goal in one line: a company draws a fence around its work locations, groups locations, writes PUNCH_LOCATION policies (one
marked default) and pins a policy on one employee; the server can answer "where may this employee punch himself today".

- Card: `tasks/active/T-0242_self-punch-parity.md` (claude-ux's card; I added Evidence for PR #578 / 32c1f789 and the S1 pointer,
  plus the S1 facts from claude-jisr: radius 50..5000 m, explicit `is_default`).
- Migration 0072 `punch_places` (after 0070 + 0071): fence columns on `work_locations` (radius 50..5000), new `time_punches`
  columns (SELF_WEB / SELF_MOBILE sources, verdict, distance, accuracy, flags, device id, work location FK), four new tenant
  tables `time_punch_positions` (4 decimals, no UPDATE grant), `time_punch_location_groups`, `time_punch_location_group_items`,
  `time_punch_policy_overrides`; all RLS ENABLE + FORCE, composite (tenant_id, id) FKs; `time_policies.kind` + PUNCH_LOCATION,
  `time_policies.is_default` (one per company and kind, only for PUNCH_LOCATION).
- Code: `people::fences` (GeoPoint text <-> millionths, set/clear fence, audit without coordinates);
  `attendance::punch_location` (rules, `decide` with the `geo` crate Haversine distance, groups, per-employee overrides,
  effective policy: override -> order -> default -> built-in BLOCKED); policy engine kind PUNCH_LOCATION + `is_default`;
  13 endpoints (fence PUT/DELETE, groups CRUD, employee punch policy PUT/DELETE, effective GET).
- Scope: effective policy out of the caller's data scope = 404; matrix rows + hidden list.
- Registries: db TENANT_TABLES 109 -> 113 + seed, isolation registry + 7 FK probes + fixture, restore-drill seed.
- Out of my zone (flagged in the PR): three one-line web fixes so the exhaustive `TimePolicyKind` maps still type-check.
- Disk: shared target `t0239/backend/target`, CARGO_INCREMENTAL=0, only my crates.

## HANDOFF
- State: PR #607 open, do not merge. origin/main (0070) merged in; TENANT_TABLES 114. Local: fmt, clippy -D warnings (my crates +
  isolation suite, with tests), unit tests green, contract check vs dumped server OK; DB/API tests in CI. Migration 0072 must merge after 0070 (T-0239) and 0071 (T-0240);
  gapless migration test red until then; TENANT_TABLES count will conflict (count rows when merging main).
- Next: claude-db signs 0072; claude-security re-reads the S1 blockers list from #583; claude-qa reviews; claude-web builds W1
  from the API contract in the PR body.
- Deferred to S2+: the self punch itself (writing positions, verdict, device), keep_outside_position, notice acknowledgement,
  retention setting + purge job, devices; SCHEDULE mode uses the employee work location until shifts carry a place; policy
  targets by group.
- Files to open first: `backend/migrations/0072_punch_places.sql`, `backend/crates/attendance/src/punch_location/mod.rs`,
  `backend/crates/attendance/src/punch_location/overrides.rs`, `backend/crates/attendance/tests/punch_places_db.rs`.
