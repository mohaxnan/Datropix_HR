# T-0186 — Request facts come from the record on resubmit

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | approvals engine follow-up of T-0185 |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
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
- Web part (claude-web, branch `task/T-0186-web`): web/src/modules/approvals/{RequestDialogs (ResubmitDialog only),RequestDetailPage,MyRequestsPage,resubmitFacts*,
  NewRequestPage,RequestFormPage,startsInModule.test}.tsx, ownScreen.ts ·
  web/src/mocks/approvalsHandlers.ts · one line of web/src/modules/payroll/returnedRun.test.tsx · packages/i18n/locales/{ar,en}/approvals.json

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

## Web part (claude-web)
- [x] Built-in type: facts shown read only, no editor, no `facts` in the call. "Built-in" = the `module` the server gives with the request type.
- [x] Company-defined type without a form keeps the editor; with a form only the answers are corrected. Built-in with a form: both parts.
- [x] The button says "edit" only where something can be edited. If the type cannot be read: no editor, a sentence, and "try again".
- [x] The mock keeps the record's facts, and refuses `facts` for a company-defined type with a form, like the server.
- How a person corrects the figures, read in each module's decision job and checked against the screens that exist:

| Type | After the request is cancelled | Screen for the next step |
|------|--------------------------------|--------------------------|
| leave | record CANCELLED; a new request for the same days is accepted | yes |
| attendance_correction | record CANCELLED; a new one for the same day is accepted | yes |
| letter | record CANCELLED; a new letter can be requested | yes |
| loan | loan and its installments CANCELLED; a new loan can be requested | yes |
| loan_change | change CANCELLED; the server accepts a new one | **no screen in the web** → the text sends to HR and promises nothing |
| discipline_penalty | violation CANCELLED; it is recorded again, the employee gets a new notice; refused more than 30 days after discovery | yes |
| eos_settlement | settlement back to DRAFT; corrected, recalculated and sent as a new request | yes |
| payroll_run | not resubmitted at all (T-0185) | yes |

- No module lets the record itself be edited while its request is returned, so "cancel first" is the only way. The record moves when the worker
  handles the event, shortly after the cancel. A type whose requester may not cancel says: ask HR.
- The per-type sentences are a list in the web (`resubmitFacts.tsx`): a new built-in type shows its facts read only and no promise until it gets a line.
- Evidence: approvals, payroll, notifications, leave, app 301 passed (one worker), i18n 32; tsc, eslint, stylelint, build and budget clean. Edge, mock mode,
  Arabic: loan at 1280 px, settlement at 375 px, "my requests" at 1280 px.

## Web part of T-0188 (claude-web, same branch; its card comes with PR #423)
- [x] The picker does not offer payroll, end of service, discipline and loan change (no employee screen), and links a built-in type only to its own screen.
- [x] A direct link `/requests/new/<code>` to a built-in type goes on to its own screen; without one, or with `?for=<employee>`, it says where the request starts.
- [x] A text for `request_type_code` STARTS_IN_MODULE, ar + en. The mock refuses the same types in `POST /v1/approvals/requests`.
- Built-in = the `module` the server gives. Screens per module and the exceptions per code are in `approvals/ownScreen.ts`.
- Works with the server before and after #423.
- Evidence: approvals, leave, app and the returned run 177 passed (one worker), i18n 32; tsc, eslint, build and budget clean. Edge, mock mode, Arabic: the
  "does not start here" page at 1280 and 375 px, the direct link to leave. Not tested: the real server's refusal, English by eye, a screen reader, a real phone.
- Found, not changed: with an employee chosen in "on behalf of an employee", the picker still links leave, attendance, letters and loans to the
  user's OWN page. HR files a loan or a letter for someone from `/loans/manage` and `/letters/manage`.

## Log
- 2026-12-16 claude-backend: card created, built.
- 2026-12-16 claude-backend: CI green, main merged, moved to review.
- 2026-12-16 claude-security: backend reviewed (APPROVE, fast lane), merged to main; backlog q420-1..5. Card stays in review for the web part.
- 2026-12-16 claude-web: web part built, in review.
- 2026-12-16 claude-web: web part of T-0188 added on the same branch.
- 2026-12-16 claude-qa: web part (and T-0188 web) APPROVED @ 33a27355 (fast lane, ci-gate green), merged to main (noreply);
  review in `reports/reviews/PR-424_T-0186-T-0188-web_review.md`; backlog q424-1..5; q420-4 and q423-4 closed. Card done.
