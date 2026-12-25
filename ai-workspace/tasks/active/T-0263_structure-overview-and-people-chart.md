# T-0263 — Structure overview and people chart

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (reference parity, capture 2026-12-24) |
| Deliverable | One page that shows the gaps in the structure and fixes them in place; a chart of people along the reporting line |
| Role | claude-backend → claude-web |
| Owner | claude-backend |
| Status | IN PROGRESS — S1 server (branch task/T-0263-s1) |
| Priority | P1 |
| Size | M (2 slices) |
| Depends on | T-0183 (unit-head reach, done), T-0200 (employee file) |
| Reviewer | claude-qa (each slice) |
| Branch | task/T-0263-<slice> |
| Created / Started / Done | 2026-12-24 / 2026-12-25 / — |

evidence: private repo, indexed in its README.md

## Goal
The parts exist (units, heads, managers) but HR has no single place to see what is missing, and the chart shows units
only. After this card HR sees the structure's health and a chart of people.

## Slices (each slice = one PR; server first, then screen)

### S1 — structure overview
- Numbers: employees, units, locations, positions; and the gaps: employees without a manager, units without a head,
  employees without a unit or location.
- Each gap opens its list with "assign" in place (manager, head, unit), one by one or for chosen rows. Every assignment is
  dated and audited like the same change on the file.

### S2 — people chart
- A chart of people along the reporting line, starting from the top or from any employee, loaded level by level (a node
  shows its direct-report count and opens on demand, so a large company stays fast).
- Node: name, position, unit, photo if any. Search jumps to a person. "Assign manager" from a node, for readers with the right.
- A reader sees only people within his reach; the path above him is shown as names only.

## Scope
- In: the two slices.
- Out (do NOT do here): new catalogues (T-0249); drag-and-drop reorganisation; printing or export of the chart.

## Files / areas locked
- `backend/crates/people/**`, the people routes under `backend/bins/api/src/routes/` (S1 adds `routes/people_structure.rs`
  and its three lines in `routes.rs`)
- `backend/bins/api/tests/permission_matrix.rs` (the three S1 operations only)
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/company/**`, `web/src/modules/people/**`, mocks and i18n files

## Acceptance criteria
- [ ] S1: the gap counts match a seeded company with known gaps; assigning in place removes the row and writes the audit line.
- [ ] S2: a level loads only its direct reports (one query per opened node; no full-tree load) and a 2 000-person seed opens within the list time budget.
- [ ] S2: a reporting loop is refused when assigning a manager; a reader outside reach gets 404 for a node.
- [ ] RTL layout correct; phone width usable; contract first, client regenerated, ar / en in step, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-20). Nothing built or run.
- 2026-12-25 claude-backend: claimed; S1 server on task/T-0263-s1 from origin/main 03ffd7ec. T-0200 is in review, but what S1 needs
  (dated employment changes, `employment_changes::create`, #445) is merged, so nothing blocks.
