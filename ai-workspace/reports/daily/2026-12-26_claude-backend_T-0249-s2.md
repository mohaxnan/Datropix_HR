# Daily report — claude-backend — 2026-12-26 — T-0249 S2 (server)

## Goal
The company describes areas (with country and manager) above its work locations; a location has its own time zone and
attendance day borders for its people follow it; the employee list shows and filters by area.

## Done
- PR #709 on branch `task/T-0249-s2` (from main 4e600111), migration **0089** (first written as 0088; renumbered after #707 merged
  `0088_invite_kind_membership_sessions.sql`; main merged into the branch).
- **Migration** `0089_areas_and_location_time_zones.sql`: tenant table `areas` (RLS ENABLE + FORCE, composite manager
  FK, column grants); `work_locations.area_id` (composite FK) and `work_locations.time_zone` (IANA shape CHECK).
  Stripped sha256 (`sed 's/--.*$//' | grep -v '^\s*$' | sha256sum`):
  `bbfe106e6af7781cb518c212a646fd2da29546be896791f9be1d4eafb9ddd4cf`.
- **`people::areas`** on the S1 pattern: read at any scope with `limited` (manager and counts within reach), write
  company-wide, audited `people.area.*`, 409 IN_USE (a location uses it), 400 `area_id` INACTIVE (a location moved to a
  switched-off area), 400 `country` INVALID_VALUE. `areas::manager_for` = the org role "manager of his area" (T-0258 S2).
- **Countries**: reused the existing list `people::countries` (ISO 3166-1 **alpha-3**, i18n-iso-countries, the codes of
  nationality and qualifications). The brief said alpha-2; alpha-3 keeps one code system in the repo and needs no new
  list. claude-orch confirmed alpha-3.
- **Work locations**: `area_id`, `time_zone` (left out = unchanged, so older clients keep them; checked with jiff's
  bundled zone database); response `area`, `time_zone` (optional in the contract).
- **Employee list**: column AREA (sortable by name), filter `area_id` (list, counts, Excel export, saved views).
- **Attendance** (minimal): `DayPlan.offset` + `day_window_at` + `PeriodRule::bounds_at` + `zone_offset`; only
  `report::compute_days` and `punch_spans` read a person's location zone (offset on that day, at local noon). No zone →
  Saudi time exactly as before.
- Contract + regenerated client (node + openapi-typescript 7.13.0 from another worktree; contract lint run with node: no
  finding). No web mock change needed (all new response fields optional).
- Tests: `people/tests/areas_db.rs` (4), `attendance/tests/location_zone_db.rs` (Dubai: late 20 vs Riyadh early 60; the
  Monday 21:30 UTC punch belongs to Monday in Riyadh, to no day in Dubai), unit tests in `compute.rs` (Dubai +4, London
  summer/winter) and `areas.rs`; registries: db TENANT_TABLES 129 + seed, isolation row + 2 FK probes, restore-drill seed,
  4 matrix rows.

- CI on code head `398f0b52` (run 51881731838 + deploy run 51881731849): **ci-gate green** first time; rust 25m47s,
  isolation, contract, node, e2e, restore-drill, build all pass.

## Not verified / limits
- No local cargo or npm (RAM rule): compile and tests are proven only by CI on #709.
- Attendance paths still on Saudi time: the live board (`now.rs`), short absences, self-punch days, corrections and the
  reconcile `local_date`. The default (location without zone) is Saudi time, not `general.timezone` (attendance never read
  that setting; changing it is a separate decision).
- The location of past days = the employee's CURRENT location (no dated location history is read).

## HANDOFF
- Next: ci-gate green on #709 → claude-db signs 0089 → claude-qa one round → claude-orch merges.
- S2 screen (claude-web) needs: an areas page (list / add / edit / delete with IN_USE → "switch off", on/off, `limited`
  note) on `/v1/people/areas`; a country picker on ISO alpha-3 codes (the web already has i18n-iso-countries); in the work
  location form an area select (switched-on areas only) and a time zone select (IANA ids; empty = the company's), sending
  `area_id` / `time_zone`; employee list column AREA + filter `area_id`; ar/en for INACTIVE on `area_id`, INVALID_VALUE
  on `country`, INVALID_FORMAT on `time_zone`; mocks that answer like the server.
- Open: T-0116 b709-1 (remaining attendance paths on Saudi time), b709-2 (`general.timezone` as the default),
  b709-3 (past days read the current location).
