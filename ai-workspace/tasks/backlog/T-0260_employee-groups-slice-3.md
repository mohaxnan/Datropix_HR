# T-0260 — Employee groups, slice 3: remaining criteria, archive, where used

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (reference parity, capture 2026-12-24) |
| Deliverable | Group rules can test the remaining employee facts; a group can be archived and shows where it is used |
| Role | claude-backend → claude-web (claude-db for the migration) |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Size | M (3 slices) |
| Depends on | T-0240 (groups slice 2), T-0238 (company fields), T-0249 S1–S3 (the new catalogues); nationality and sex criteria wait for counsel |
| Reviewer | claude-qa (each slice) · claude-security on S1 (a criterion must not reveal a field the group editor cannot read) |
| Branch | task/T-0260-<slice> |
| Created / Started / Done | 2026-12-24 / — / — |

evidence: private repo, indexed in its README.md

## Goal
Groups decide who a rule, a leave type, a pay group or an exit plan applies to, so their criteria must cover what HR
really sorts people by. This card adds the missing criteria and the housekeeping around groups.

## Slices (each slice = one PR; server first, then screen)

### S1 — more criteria
- Hire-date range (from / to, or "in service more / less than N months"); "is a manager" (has direct reports);
  "field is empty / has a value" for any criterion field.
- Company fields of kind number (ranges), date (ranges) and yes / no, beside the choice fields that exist.
- The catalogues of T-0249: business unit, grade, area, employment type, labour-supply company.
- Nationality and sex are NOT added until counsel answers whether they may drive rules (lawyer question list).

### S2 — archive and where used
- A group can be archived: it keeps its past effects, is not offered for new uses, and can be restored.
- "Where used": counters and a list per kind of use (leave type audience, task rule, approval condition, pay group,
  exit plan, role). A group in use is not deleted (exists) and now says exactly where.

### S3 — company fields housekeeping (small)
- The company-field list shows how many employee files hold a value for each field; HR chooses the file section a field
  is shown in. A field with values warns before it is switched off.

## Scope
- In: the three slices.
- Out (do NOT do here): giving a role to a group (security depth card, later); the catalogues themselves (T-0249).

## Files / areas locked
- `backend/migrations/` (one new migration if needed; number reserved by claude-orch)
- `backend/crates/people/**` (groups, company fields), their routes under `backend/bins/api/src/routes/`
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/people/**`, `web/src/modules/company/**`, mocks and i18n files

## Acceptance criteria
- [ ] S1: each new criterion has a membership test (in and out), including the border days of a date range and an empty value.
- [ ] S1: a group editor without the right to read a field cannot build a criterion on it, and member counts do not leak it.
- [ ] S1: no nationality or sex criterion exists in the contract.
- [ ] S2: an archived group is not offered in any picker, still resolves for its existing uses, and restores cleanly; "where used" matches the real uses in a seeded company.
- [ ] S3: the value count is right and within the reader's reach; moving a field to another section shows it there on the file.
- [ ] Existing group tests green without change; contract first, client regenerated, ar / en in step, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-19). Nothing built or run.
