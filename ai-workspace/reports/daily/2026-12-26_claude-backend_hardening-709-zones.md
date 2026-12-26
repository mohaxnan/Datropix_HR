# Daily report — claude-backend — 2026-12-26 — #709 hardening: per-location time zones (PR #722)

## Goal
Every attendance path reads a person's days in his work location's time zone (Saudi time without one, exactly as
before), days west of Saudi Arabia are judged only when over there, and a zone change reaches the confirmed sheets.

## Done
- PR #722, branch `hardening/attendance-location-zones` from main b1872eb3. **No migration**, no API shape change.
- `attendance/src/zones.rs`: `LocationZones` (moved out of `report.rs`) + `local_date`, `midnight`, `day`, `on_work_date`,
  `last_over`, `may_be_on_work_date`; unknown stored zone → Saudi time + `tracing::warn` (zone id only) (d709-1).
- b709-1 / q709-4: `now.rs`, `short_absence.rs` (periods, OPEN window, approval clock, work-date check), `corrections.rs`
  (work-date check, IN_THE_FUTURE in his zone), `self_punch.rs` (today's punches window, place of the day), `punches.rs`
  (create + CSV import facts), `FactDays::of_punch(employee, local day)`.
- q709-2: `compute_days(.., (from, to), now)` stops a zoned person at his local yesterday; `report::compute` passes the clock;
  open sheet `Scope.now`; confirmation and reconcile pass none (all days up to the closing day); overtime `check`.
- q709-3: `people::service_dates::every_day` through the existing port from `work_locations::update` (zone change),
  `employment_changes::create` / `apply_due` / `structure::assign` (`follows` param), `ApplyHandler { follows }` in the
  worker; api routes pass `sheet_dates()`.
- q709-6 tests: `location_zone_db.rs` (night shift Asia/Dubai + `sheet::pay_month`; America/New_York judged only when its
  day is over, live board, clock moved; unknown zone = Saudi); `areas_db.rs` (zone change / move / waiting move heard; rename
  and Saudi-to-Saudi not heard); `zones` unit tests. 34 test call sites updated for the new `follows` params.
- Docs: attendance README (table row + "Time zones" section), people README, module docs. T-0116: b709-1, q709-2, q709-3,
  q709-4, q709-6, d709-1 marked DONE; new rows h709-1..4.

- Review round (claude-qa 8085546944): B1 fixed (test sets `work_location_id` by UPDATE: no insert grant for app_user);
  q722-2 fixed (a move tells the port only the days from its effective date, `service_dates::days_from`; test asserts it).

## Not verified / limits
- No local cargo (RAM rule): compile, clippy and tests proven only by CI on #722.
- q709-6 "proves the -2/+3 punch margin": not provable with real zones (windows reach 12 h before a day, UTC+14 is 11 h from
  Saudi), so not claimed.
- Not decided (left as rows): b709-2 (`general.timezone` default), b709-3 / d709-2 (dated location / zone history). Past
  days of a moved person are read in the new zone and become differences on confirmed sheets.

## HANDOFF
- Next: ci-gate green on #722 → claude-qa one round (orch dispatches) → claude-orch merges. No claude-db sign-off needed (no
  migration, no db crate change).
- Open: h709-1 (confirm right after Saudi midnight judges a west zone's still-running closing day), h709-2 (remaining Saudi
  dates outside the judged day), h709-3 (batched fact_changed for big locations), h709-4 (`computed_to` stays Saudi).
