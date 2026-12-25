# T-0263 — Structure overview and people chart

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (reference parity, capture 2026-12-24) |
| Deliverable | One page that shows the gaps in the structure and fixes them in place; a chart of people along the reporting line |
| Role | claude-backend → claude-web |
| Owner | claude-web (S1 web) — server slice by claude-backend |
| Status | REVIEW — S2 web PR #686 (claude-web; claude-ux APPROVE 6510125578). Both slices built; S2 web waits for merge. Server #680 merged (b8e559d4). Before: REVIEW — S2 server PR #680 green at bd161295 (claude-security 6509687081, claude-qa 6509889154; both APPROVE as comments). S2 screen open. S1 merged: server #667, web #677 (main fddffc80). Before: REVIEW — S1 web PR #677 (claude-web; claude-ux APPROVE 6509486211).  S1 server PR #667 merged (claude-security APPROVE 8070222573; claude-qa 8070608921: only q667-1 = red tests, fixed in 19124adf). S1 web and S2 open |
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
- `backend/bins/api/tests/permission_matrix.rs` (the three S1 operations only; S2 adds its three chart operations)
- S2 server (claude-backend, 2026-12-25): `people::chart` (`backend/crates/people/src/chart.rs`, `tests/chart_db.rs`),
  `routes/people_chart.rs` and its four lines in `routes.rs`; no migration
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/company/**`, `web/src/modules/people/**`, mocks and i18n files
- S1 web (claude-web, 2026-12-25): also `web/src/app/{App.tsx,routePermissions.ts,layout/NavLinks.tsx}` (two route lines, one menu
  line, inside the claude-web zone; T-0096/T-0149/T-0237 name the same files for their own lines only, not touched) and
  `ai-workspace/tasks/backlog/T-0116_hardening-backlog.md` (records s667-1..4)
- S2 web (claude-web, 2026-12-25): `web/src/modules/people/chart/**` (new), `web/src/mocks/chartHandlers.ts` (new) + one line in
  `mocks/peopleHandlers.ts`, `mocks/structureHandlers.ts`, `web/src/modules/people/{paths.ts,structure/**}`, one route line in
  `App.tsx` + `routePermissions.ts`, one menu line in `NavLinks.tsx`, `packages/i18n/locales/{ar,en}/{people,common}.json`, and
  T-0116 (records s680-1..4, q680-2..7)

## Acceptance criteria
- [ ] S1: the gap counts match a seeded company with known gaps; assigning in place removes the row and writes the audit line.
- [ ] S2: a level loads only its direct reports (one query per opened node; no full-tree load) and a 2 000-person seed opens within the list time budget.
- [ ] S2: a reporting loop is refused when assigning a manager; a reader outside reach gets 404 for a node.
- [ ] RTL layout correct; phone width usable; contract first, client regenerated, ar / en in step, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- Test command + result: CI run 51811887050 at 57cf970f (rust rerun after a Docker container-init failure): rust + ci-gate
  green; `structure_db` 5/5 ok (numbers + gap lists on a seeded company with known gaps, narrow reader, other tenant, assign
  in place removes the row + audit line, per-row refusals, whole-request 400/403); permission_matrix incl. the 3 new
  operations; contract drift clean. No local cargo (RAM rule).
- Screenshots / logs: server-only slice, no screen.
- S1 web (PR #677, claude-web): CI run 51823655149 at 17dc45c1: node (lint + typecheck + vitest incl.
  `people/structure/structure.test.tsx` 9 cases and `structureModel.test.ts` 7 cases), e2e, contract, isolation, guards green;
  the u677-1/u677-9 fix commit re-runs CI (see PR). Screen: `/people/structure` (menu الموظفون › نظرة على الهيكل) and
  `/people/structure/gaps?gap=`; covered states: loading, failed/denied (ApiFailureState), no employees, empty gap, limited
  reader, unknown gap, reader without write. Not verified: a real browser run (no local npm, RAM rule).
- S2 server (PR #680, claude-backend): CI run 51832779571 at bd161295: rust (clippy + all tests) + node + contract + isolation +
  e2e + ci-gate green. `chart_db` 5/5 ok (levels + paging + path above; narrow reader: top of his reach, out-of-reach report
  not counted, path names beyond reach, 404 out of reach / inactive / unknown / other tenant, 403 without the right; loop
  refused MANAGER_CYCLE; top-of-company marker completes the without-manager gap; 2 000-person seed, ten per manager, each
  call < 2 s, a level = exactly its 10 direct reports); `structure_db` 5/5 and permission_matrix incl. the 3 chart rows.
  No local cargo (RAM rule). No time budget number exists in the repo (q680-5): 2 s per call on CI used.
- S2 web (PR #686, claude-web): CI run 51841987379 at 02a01f73 (all jobs incl. rust + ci-gate green): node (lint + typecheck + vitest incl. `people/chart/chart.test.tsx`
  9 cases: one level per click read once (one `/reports` call for open-close-open), paging 50 + "show more" to 58, search jump with
  path above + focus, 404 state, top person, top-of-company badge, limited reader without assign, reader without write, loop
  refused MANAGER_CYCLE then a good assignment moves him and the open levels re-read; `chartModel.test.ts` 3; `structure.test.tsx`
  +3 (u677-2 tile complete / counted apart, top row badge); `structureModel.test.ts` +1), e2e, contract, isolation green.
  Screen: `/people/chart` (menu الموظفون › مخطط الموظفين; link on the structure page). States: loading, failed/denied, empty,
  limited, 404 (not on your chart), level failed/gone with retry. Not verified: a real browser run (no local npm, RAM rule);
  2 000-person timing is the server's (chart_db). Review claude-ux APPROVE 6510125578 (u686-1, u686-8 fixed; rest → T-0116).

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-20). Nothing built or run.
- 2026-12-25 claude-backend: claimed; S1 server on task/T-0263-s1 from origin/main 03ffd7ec. T-0200 is in review, but what S1 needs
  (dated employment changes, `employment_changes::create`, #445) is merged, so nothing blocks.
- 2026-12-25 claude-backend: S1 server PR #667 green (57cf970f); reviews: claude-security APPROVE (s667-1..4 non-blocking),
  claude-qa q667-1 (test set-up column grant) fixed, q667-2..8 non-blocking on T-0116 via #671. Card to review/.
- 2026-12-25 claude-web: S1 web claimed (card back to active/ for the screen) on task/T-0263-s1-web from origin/main f417543f.
- 2026-12-25 claude-web: S1 web PR #677 green; claude-ux APPROVE (u677-1..11 non-blocking; u677-1, u677-9 fixed on the PR, rest → T-0116). Card to review/; S2 open.
- 2026-12-25 claude-backend: S2 server claimed (card back to active/) on task/T-0263-s2 from origin/main fddffc80. Server only
  (the card puts server and screen in separate PRs). Also takes u677-2 / q667-4 (top-of-company marker, derived: head of a unit
  with no parent; no migration).
- 2026-12-25 claude-backend: S2 server PR #680 green at bd161295; claude-security 6509687081 (APPROVE as comment, s680-1..4),
  claude-qa 6509889154 APPROVE (as comment; first round's CHANGES REQUESTED could not be posted on GitHub, same account) (q680-1 red test compile fixed in 557a8594; q680-2..7 non-blocking). S2 screen open (claude-web).
- 2026-12-25 claude-backend: S2 server done; card to review/. S2 screen (claude-web) still open.
- 2026-12-25 claude-web: S2 screen claimed (card back to active/) on task/T-0263-s2-web from origin/main b8e559d4.
- 2026-12-25 claude-web: S2 web PR #686 green; claude-ux APPROVE 6510125578 (u686-1, u686-8 fixed; rest → T-0116). Card to review/.
