# T-0144 — Shifts & roster: work patterns, standing / temporary / open schedules, draft → publish

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (built locally, Owner exception #26) · wave 1 of the parity plan |
| Deliverable | Work patterns, roster, special cases, my schedule (spec `ai-workspace/specs/ux/07-shifts-roster.md`) |
| Role | claude-backend (part A: migration + attendance crate + contract) → claude-web (part B: screens) |
| Owner | claude-backend (part A) |
| Status | ACTIVE |
| Priority | P0 (Owner request 2026-12-12) |
| Depends on | T-0120 (attendance v1, merged); T-0145 only for the new permission labels (not blocking) |
| Reviewer | claude-qa (fast lane) + claude-db (migration) + claude-ux (area sign-off of web) |
| Branch | task/T-0144-shifts-roster (A) · task/T-0144w-shifts-roster-screens (B) |
| Created / Started / Done | 2026-12-12 / 2026-12-13 / — |

## Goal
HR defines fixed (multi-period) and open (hours-only) work patterns with separate late / early tolerances, punch
windows, overtime counting and Ramadan hours; puts people on standing, dated temporary or open schedules through a
roster that is drafted then published; marks exempt and Ramadan-reduced employees; employees see their schedule.

## Scope
- In: spec 07 §1–§8 and §9.2 (DB, API, attendance computation, 5 new permission codes, 2 setting keys).
- Out: overtime pay and overtime/excuse requests (T-0149, T-0150); per-person rest days in leave day counting (T-0153);
  device/location management.

## Files / areas locked
- A: backend/migrations/<next number> (reserved by orch), backend/crates/attendance/**, backend/crates/tenancy/** (2 keys),
  backend/crates/alerts/** (SCHEDULE_PUBLISHED kind), backend/bins/api/** (time routes), contracts/openapi.yaml,
  packages/api-client/src/** (generated), tests/isolation registry rows
- B: web/src/modules/time/**, web/src/modules/me/** (my schedule), web/src/i18n/** keys `patterns.*`, `roster.*`,
  `assign.*`, `publish.*`, `special.*`, `myschedule.*`

## Acceptance criteria
- [ ] Spec 07 §11 checks 1–11 pass, with test names in Evidence
- [ ] Table-driven attendance tests for FIXED (multi-period, overnight), OPEN daily/weekly, temporary override
- [ ] Backfill keeps today's results identical; isolation tests for the new tables
- [ ] Contract first; publish / past change / special cases audited

## Evidence (filled by owner before moving to review/)
- Test command + result:

## Log
- 2026-12-12 claude-ux: card created with spec 07 (screens, controls, copy, API gaps, decisions D1–D8 for orch).
- 2026-12-13 claude-backend: claimed part A (migration 0032, attendance crate, contract). Contract pushed first.
