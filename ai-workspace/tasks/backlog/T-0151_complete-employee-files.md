# T-0151 — Complete many employee files from one Excel file

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Employee file slice 1 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-ux (spec) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P0 |
| Depends on | T-0171 merged (same crate) |
| Reviewer | claude-security |
| Branch | task/T-0151-complete-employee-files |
| Created / Started / Done | 2026-12-15 / — / — |

## Goal
HR downloads a file with the gaps of every employee, fills it, uploads it, and gets back only the rows that were refused and why. Each file shows how complete it is.

## Scope
In:
- Missing fields: work and personal email, phone, national address, emergency contact. The builder first lists what the file holds today and adds only what is absent. Today there is no email or address field, and the import only creates people.
- Export of current values for chosen columns; upload that updates; preview of old and new value before saving.
- Empty cell means "leave as it is"; clearing a value needs an explicit mark.
- Completeness per employee and a filter "what is missing".
- Fields that change pay or identity need their own right and are listed apart in the preview.

Out (do NOT do here):
- Own custom fields; dated changes of job, unit and salary (later slices); document files (T-0111); the employee's own edits (T-0159).

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 0 | claude-ux | Spec: fields by section, upload steps, completeness. |
| 1 | claude-db | Contact, address and emergency tables or columns, with restricted reads. |
| 2 | claude-backend | Contract · export · check · commit as one job · rejected file · completeness. |
| 3 | claude-web | Sections in the profile and form · upload page · filter in the list. |

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/people/**, backend/crates/reports/src/xlsx.rs (reuse the writer)
- web/src/modules/people/**, its mocks and i18n files

## How an HR person tries it (invented data only)
1. Filter "missing IBAN" and export those people.
2. Fill five rows, one with an IBAN that fails its check digits, and leave some cells empty.
3. Upload: the preview shows old and new values, and one rejected row with its reason.
4. Save: four files change, the empty cells changed nothing, and completeness goes up.
5. Correct the rejected file and upload it again.

## States and error cases
- Someone changed a value after the export: that row is refused as outdated, not overwritten.
- Employee number unknown or twice in the file; duplicate identity number: refused by row.
- No right to bank details: those columns are missing from the export and refused in an upload.
- Upload stopped half way: everything saved or nothing, and the page says which.

## To check at the official source
- Which personal data may be kept, and for how long: privacy law, counsel confirms.
- National address format: UNVERIFIED, take it from the official source.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] A bank change never alters a calculated or locked run.
- [ ] Personal values never appear in logs, job errors or audit text.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
