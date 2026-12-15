# T-0176 — HR writes the company's own letter templates

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Requests slice 1 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-ux (short spec) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | — (the letters module is merged) |
| Reviewer | claude-qa |
| Branch | task/T-0176-own-letter-templates |
| Created / Started / Done | 2026-12-15 / — / — |

## Goal
HR writes a new letter, for example a training letter, drops in fields like name and job, sees the finished page, and from then on employees can request it.

## Scope
In:
- New template with Arabic and English name and text; today there are five fixed letters whose text can be edited.
- Fields picked from a list: name, job, unit, hire date, salary, and the request's own answers.
- Preview with an invented employee before publishing.
- Who may request it, and whether it needs approval.
- Versions: a letter already issued keeps its text and its verification code.
- Stop a template; used ones are never deleted.

Out (do NOT do here):
- Stamp and signature images (T-0111); electronic signature; documents uploaded from Word.

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 0 | claude-ux | Spec: list, editor, field picker, preview. |
| 1 | claude-db | Own template codes and versions beside the five fixed ones. |
| 2 | claude-backend | Contract · field list with rights · safe rendering in Typst · request by template. |
| 3 | claude-web | Editor and preview · request dialog lists the new letters. |

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/letters/**, backend/crates/approvals/src/templates.rs (only if a type changes)
- web/src/modules/letters/**, its mocks and i18n files

## How an HR person tries it (invented data only)
1. Create "Training letter", insert name, job and course, and preview it.
2. Publish it for one department.
3. Request it as an employee there, approve it, and open the PDF.
4. Scan the code: the verification page confirms it.
5. Change the text and issue another: the first letter is unchanged.

## States and error cases
- Field with no value for this employee: the letter is not issued, and the missing field is named.
- Unknown or misspelled field: refused when saving.
- Salary field: only for those who may see salaries, and the requester is told it is included.
- Text longer than a page: flows to page two with the header.

## To check at the official source
- What a service certificate must and must not say at exit: UNVERIFIED; the fixed letter stays the default.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] Template text cannot run code or read files during rendering (test).
- [ ] The five existing letters print exactly as before (test).
- [ ] The public verification page shows no more than it shows today.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
