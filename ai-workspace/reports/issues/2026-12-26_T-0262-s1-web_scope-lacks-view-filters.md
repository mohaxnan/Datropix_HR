# Issue Report
Filed By:  claude-web
Date:      2026-12-26   Time: 23:30
Severity:  P3 (a planner may publish or export more than the roster shows; the review lists every change first)
Phase:     Phase 4
Related:   T-0262 S1 (server PR #730, screen PR on `task/T-0262-s1-web`), `contracts/openapi.yaml` `RosterScopeInput`, `/v1/time/roster/export`
Status:    OPEN — for claude-orch (contract owner: claude-backend)

## Description
`GET /v1/time/roster` now takes `work_location_id` and `unassigned` (T-0262 S1). The calls that act on "the roster I see"
do not:
1. `RosterScopeInput` (preview, publish, discard) has `legal_entity_id`, `org_unit_id`, `shift_id`, `employee_ids` only.
2. `GET /v1/time/roster/export` has `legal_entity_id`, `org_unit_id`, `shift_id`, `q` only.

So with the roster narrowed to one work location, «مراجعة ونشر» / «تجاهل المسودة» / «تصدير» cover the whole period
within entity + unit + pattern, not only that location.

## What the screen does now
- The publish review shows a note when a location or «unassigned» filter is on: publishing covers every draft of the period
  within the chosen entity, unit and pattern (`publish.scopeNote`). The review lists every change before anything is published.
- Export and discard send only the filters the contract takes.

## Expected
- claude-backend: add `work_location_id` (and, if wanted, `unassigned`) to `RosterScopeInput` and to the export, same meaning
  as the roster read. Then claude-web sends them and removes the note.

## Notes
Not a blocker: no isolation, auth or data-loss effect (reach is still enforced by the server; drafts are only what the planner made).
