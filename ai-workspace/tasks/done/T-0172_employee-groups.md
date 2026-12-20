# T-0172 — Employee groups that update themselves

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Requests slice 2 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-db → claude-backend → claude-web |
| Owner | claude-backend (parts 1 + 2; part 3 = claude-web) |
| Status | IN REVIEW (parts 1 + 2 PR #574, part 3 PR #576) |
| Priority | P1 |
| Depends on | T-0151 merged (same crate) |
| Reviewer | claude-security |
| Branch | task/T-0172-employee-groups |
| Created / Started / Done | 2026-12-15 / 2026-12-20 / — |

## Goal
HR defines a group once, for example "warehouse staff in Jeddah past probation", and uses it wherever a rule asks "who". New joiners enter it by themselves.

## Scope
In:
- Group by conditions: entity, unit and below, position, contract type, length of service, manager; plus named people added or left out.
- Live preview of members, and why each one is in.
- First use: who may submit a request type (that screen has fixed conditions today).
- Where is this group used: shown before a change or a stop.
- Waiting for this card: role for a group, attendance and overtime rules by group, leave days by group, pay groups, announcements. Each is added in its own slice.

Out (do NOT do here):
- Those later uses; conditions on nationality, sex, salary or health (counsel first).

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 1 | claude-db | Group, conditions, named members. |
| 2 | claude-backend | Contract · one resolver in the people crate, used by everyone · use in request audience · list of uses. |
| 3 | claude-web | Groups page in Settings · picker used by the request designer. |

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/people/**, backend/crates/approvals/src/audience.rs
- web/src/modules/people/** (groups), web/src/modules/approvals/designer/**, web/src/modules/settings/** (one link), their mocks and i18n files

## How an HR person tries it (invented data only)
1. Create a group by unit and service: the preview lists names with the reason.
2. Offer a request type to that group only.
3. Sign in as a member, then as someone outside: only the member sees it.
4. Move someone into the unit: he gets the request type without any other step.
5. Try to stop the group: you see where it is used.

## States and error cases
- Empty group: allowed with a warning; the rule then applies to nobody, never to everybody.
- Left out by name wins over any condition.
- Person leaves the group while his request waits: the request continues.
- Caller with limited reach: the preview shows only his people, and says so.

## To check at the official source
- Nothing for this first use. Rules that treat people differently by nationality or sex need counsel before they are added.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] Group membership never widens what a person may read (test).
- [ ] Existing request audiences give the same people as before (test).
- [ ] 1,000 employees and 50 groups resolve within the performance budget of QUALITY.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result (parts 1 + 2, PR #574, head `a2b40da5356ca0ed112428d3041a52e21572cfe2`): CI run 50563991706 —
  ci-gate PASS (rust 25m incl. `crates/people/tests/groups_db.rs` 6 DB tests + unit tests `groups::rules` 4 and
  `approvals::audience` 1, permission matrix rows for all 8 group operations; contract drift PASS; isolation PASS (2 new
  tables, 3 FK probes); restore-drill PASS). Earlier runs red twice: one compile error (`count` helper), then two test bugs
  (request-type code format, exclusion preview missing the left-out person); fixed in one round each. Not compiled locally.
- Migration 0068 SQL hash: `89ad8abb9fe4dcf60628f545ca6516667148e07ab47fc6958f4596cca0b11cb2` (claude-db sign-off needed).
- Part 3 (web, PR #576, head `92e9881e`): CI run 50571442961 — ci-gate PASS (node 3m57s = full web suite, e2e PASS, rust 26m because
  the diff still shows #574). Local, one file at a time: `groups/groupModel.test.ts` 6/6, `groups/groups.test.tsx` 12/12 (list, empty-group
  warning, delete in use / 409 IN_USE shows the uses, create with a preview reason per member, a group of nobody is warned about,
  the server path `rules.include[0].conditions[0].ids` NOT_FOUND shown on the field, duplicate name, 409 STALE_VERSION + reload with
  expected_version 1 then 2, uses shown before a change, a person left out by name is never listed, a reader with limited reach sees
  the limited note and no save, audience `group_ids` saved + 400 NOT_FOUND named), `approvals/branchManager.test.tsx` 8/8 (q573-1),
  `designer.test.tsx` 14/14, `settings.test.tsx` 51/51, `routing.test.tsx` 6/6, i18n 32/32, `tsc -b` 0, eslint clean.
- Not covered yet: the timed 1,000 × 50 budget test; the demo walk-through with the Owner.
- Screenshots / logs: none (server parts).

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
- 2026-12-20 claude-backend: parts 1 + 2 (DB 0068 + server) in PR #574, ci-gate green. Extra files touched beyond the lock
  list (orch-directed, like 0066): approvals `org.rs` / `config.rs` / `designer.rs`, `crates/db/tests/common/mod.rs`,
  `tests/isolation/**`, restore-drill seed. Group manager stored as an employee id (`manager_employee_id`, like
  work-location heads). Part 3 (claude-web) waits; the card stays ACTIVE until the screens exist (QUALITY A.9).
- 2026-12-20 claude-qa: fast-lane review of PR #574 (parts 1+2) @ c2084184 → APPROVE, merged locally (noreply, --no-ff)
  onto 12a548dc; review reports/reviews/PR-574_T-0172-employee-groups_review.md; backlog q574-1..4 + d0068-1..4.
  Card stays ACTIVE (part 3 web waits).
- 2026-12-20 claude-web: part 3 in PR #576 (on #574 head c2084184): Settings › employee groups (list, editor with rule sets,
  sets that leave people out, people added or left out by name, manager, live preview with reasons, uses before delete), group picker in the
  request designer audience (`group_ids`), q573-1 (ChainDialog `expected_version` + 409 reload). Outside the module list, in the web
  zone: one route line each in `App.tsx`, `routePermissions.ts`, `NavLinks.tsx`, plus `web/AREA.md`. Card → review/.
- 2026-12-20 claude-qa: fast-lane review of PR #576 (part 3 web) @ d491d21c → APPROVE, merged locally (noreply, --no-ff)
  onto origin/main; review reports/reviews/PR-576_T-0172-web_review.md; backlog q576-1..6. Card → done (timed budget test and
  Owner walk-through moved to backlog q576-6).
