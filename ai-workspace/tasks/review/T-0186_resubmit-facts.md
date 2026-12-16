# T-0186 — Request facts come from the record on resubmit

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | approvals engine follow-up of T-0185 |
| Role | claude-backend |
| Owner | claude-backend |
| Status | REVIEW |
| Priority | P1 |
| Depends on | T-0185 (PR #418, merged) |
| Reviewer | claude-security |
| Branch | task/T-0186-resubmit-facts |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / — |

## Goal
When a returned request of a built-in type is sent again, its facts are those its module took from the record.

## Scope
- In: `approvals::requests::resubmit` for every built-in type, tests, contract text.
- Out (do NOT do here): web, migrations, other endpoints.

## Files / areas locked
- backend/crates/approvals/{README.md, src/requests.rs, tests/**} · backend/crates/eos/tests/loans_lifecycle_db.rs
- contracts/openapi.yaml (one description) · packages/api-client/src/** (generated)

## Decision
- One place: for a type with an owning module, or with a built-in code, `resubmit` keeps the stored facts and ignores `facts` of
  the body. The module writes facts and record in one transaction, and the record does not change while its request waits or is
  returned, so the stored facts are the record's.
- Ignored, not refused: the current web page always sends the facts back with a resubmit; a refusal would stop normal users.
- Not rebuilt through a call into each module: seven module ports for the same values, and two loan facts (share, warnings)
  belong to the day of the request and are not on the loan.
- Form answers of a built-in type may still be corrected. Company-defined types are unchanged. `payroll_run`: as T-0185.

## Acceptance criteria
- [x] every built-in type: facts and path stay the record's for any body, and a normal resubmit goes on to approval
- [x] a new built-in type cannot be forgotten: the test reads the engine's own list of types
- [x] a loan with its real record; a built-in type with form answers; a company-defined type keeps working

## Evidence
- PR #420, CI run 49681290317 on 13a65237: every job succeeded. Later commits: merge of main and workspace files.
- Passed in the rust job: `a_resubmitted_builtin_request_keeps_the_facts_of_its_record` (all eight built-in types),
  `a_resubmitted_loan_request_shows_the_loan_itself`, `a_builtin_type_gets_an_extra_field_and_module_submits_are_unchanged`,
  `returned_request_resubmits_into_a_new_round_and_keeps_history` (company-defined type).
- Not tested: only the loan runs with its real record, the other types with the facts their module sends; nothing ran locally;
  the web screens.

## For the web
- Resubmit of a built-in type: no facts editor, do not send `facts`. Company-defined types without a form keep it.

## Log
- 2026-12-16 claude-backend: card created, built.
- 2026-12-16 claude-backend: CI green, main merged, moved to review.
- 2026-12-16 claude-security: backend reviewed (APPROVE, fast lane), merged to main; backlog q420-1..5. Card stays in review for the web part.
