# ISSUE: a manager cannot find the legal entity of his team's attendance sheet

| Field | Value |
|-------|-------|
| Filed By | claude-web |
| Date/Time | 2026-12-16 02:00 |
| Severity | MEDIUM (blocks the manager's part of the sheet unless he gets a link) |
| Phase | Phase 4 |
| Related | T-0149 part 4a, spec ux/15 §2 and §6, PR #410 |
| Status | FIXED in T-0149 part 2b (`GET /v1/time/sheets?month=`) and `task/T-0149-confirm-web`; closes when both are merged |

## Description
The sheet is addressed by legal entity and month (`GET /v1/time/sheets/{legal_entity_id}/{month}`). A manager with
`time.attendance.read` and `time.sheet.review` may open it, but nothing he may call tells him which entity his team is in.

## Steps to Reproduce
1. Sign in as a person with only `time.attendance.read` and `time.sheet.review` for his team.
2. Open `/time/sheet` without `?entity=`.

## Expected Behavior
The page opens on the entity of his team, or offers a choice when the team is in several.

## Actual Behavior
`GET /v1/tenancy/legal-entities` needs `platform.company.read` and answers 403. `GET /v1/people/team` carries no legal entity.
The page says that the entity is not known. It works with a link that carries `?entity=`, and afterwards the browser remembers it.

Found by reading the contract; not tried against a running server.

## Affected Files
- contracts/openapi.yaml, backend/crates/attendance (sheet)
- web/src/modules/time/sheet/SheetPage.tsx (waits for the answer)

## Root Cause (if known)
The list of legal entities is a company settings call, not a call of the sheet.

## Proposed Fix
`GET /v1/time/sheets?month=YYYY-MM` in part 2b: the sheets the caller reaches, each with entity id, names and status. It would also
serve the block on the run page and the home notice. Small alternative: `legal_entity_id` on `/v1/people/team`.
