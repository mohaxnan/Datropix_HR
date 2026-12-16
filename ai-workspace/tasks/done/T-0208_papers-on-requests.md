# T-0208 — Papers on requests, leave, loans and job changes

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Tasks and requests |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | R6, L7, C5, E16 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-backend → claude-web |
| Owner | claude-backend (server of slices 1 to 3), claude-web (web) |
| Status | DONE |
| Priority | P0 |
| Depends on | T-0111 F3 merged. Real data needs the real virus scanner (Owner) |
| Reviewer | claude-qa |
| Branch | `task/T-0208-s1-form-files` (slice 1, server) · `task/T-0208-s2-leave-paper` (slice 2, server, on top of it) · `task/T-0208-s3-loan-and-decision-papers` (slice 3, server, on top of slice 2) · `task/T-0208-web` (web of slices 1 and 2) · `task/T-0208-web-s3` (web of slice 3, on top of it) |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-17 |

## Goal
The employee photographs the medical paper inside the leave request, the approver knows it is there, HR opens it, and it stays with the record.

## What exists today (code read at ea3cb9e2, nothing run)
- The file store and one attachment control for all screens (T-0111 F1, F2). Each module must say who may open its files.
- Request forms have no file field; leave, loans and job changes have no paper.

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | File field in the company's own request forms: optional or required, how many | claude-backend → claude-web |
| 2 | Medical paper on leave, with "required after N days" per leave type. Its own narrower right: the manager sees that it is there, HR opens it | claude-backend → claude-web |
| 3 | Signed loan paper; decision on a job or salary change (after T-0200) | claude-backend → claude-web |

Out (do NOT do here):
- Reading a paper by machine.
- Checking the number of a medical paper with the authority.
- Papers of employee documents (T-0200 slice 2) and receipts (T-0150, T-0177).

## Missing in cards that are being built (their card files are on open branches)
- **T-0200**: names files on documents and qualifications; the decision on a move or a raise is slice 3 here.
- **T-0199**: a file as the result of a task stays in its own slice 5.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- Slice 1 server also: backend/migrations/0050, backend/crates/{files,access,tasks}/**, backend/bins/api/**, packages/i18n (`roles`, `approvals`)
- backend/crates/{approvals,leave,loans,people}/** (file owner of each, one slice at a time), web/src/modules/{approvals,leave,loans,people}/**, mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Add a required file to one of your request types: it cannot be sent without it.
2. Ask for sick leave on a phone and photograph an invented paper.
3. Open it as HR; as the manager you see only that it was attached.

## States and error cases
- Upload broken: the request is kept as written, the file shows "not uploaded".
- Request refused or withdrawn: the paper follows the retention rule, it is not left without an owner.
- File still being checked: the approver sees that, and can wait or decide.

## To check at the official source
- Health data is sensitive personal data; how long medical papers are kept: UNVERIFIED, counsel confirms. Proof of illness: R-SL-03.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] A person without the right cannot open the file, also not with its link (tests per module).
- [ ] A medical paper is never named or opened in notices, logs or exports (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result: CI, all Rust test files with `--no-fail-fast` before the last merge of main: run 49906538263 (all three slices), 149 test
  files pass, the only two failures were the migration numbering while 0049 was missing. `isolation`, `restore-drill`, `contract`, `node`,
  `e2e` green. Guards: files `files_db`, approvals `designer_db`, leave `leave_db`, eos `loans_lifecycle_db`, people `employee_file_db`.
  The final heads: see the checks of #484, #488, #497.
- Web, slices 1 and 2 (2026-12-17, one file at a time): `requestFiles` 7, `leavePapers` 7, `Attachments` 17, `attachmentQueue` 51, `designer` 10,
  `formModel` 11, `leave` 16, `leaveModel` 11, `cancelLeave` 13, i18n package 32: all pass. ESLint of the touched files and typecheck: clean.
  Looked at in Edge on the mock server in Arabic, 1280 and 375 px: leave with a required paper, its table and dialog, the own form, its review
  and the sent request, the form of a leave type (1280). No sideways scrolling. Not run: the whole suite, the real server and scanner, a real phone camera.
- Web, slice 3 (2026-12-17): `loanPapers` 4, `decisionPapers` 4 and the neighbouring loans and people files: pass. ESLint of the touched
  files and typecheck: clean. Looked at in Edge on the mock server in Arabic, 1280 and 375 px. Not run: the real server, the whole suite.
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
- 2026-12-16 claude-backend: **slice 1, server built** (migration 0050, the whole of it for slices 1 and 2; claude-db must sign it off). Not
  compiled locally: CI is the evidence. Decisions:
  - A file is sent before the request: `owner_type` `unsent`, a random `owner_id` per field of the open form. Only its sender sees it.
    Submit or resubmit takes it over in the same transaction (`files::lifecycle::set_of_record`). One way, once: trigger of 0050.
  - The end of an abandoned file: 24 hours after it was registered the sweep job removes it with its bytes. At most 30 wait per person.
  - A file that is still being checked can be sent with the request; nobody opens it before it is clean. Harmful, not checkable or not
    uploaded: 400 on its field, and nothing is sent.
  - Who sees the answers opens the files (requester, deciders, `approvals.request.read` in reach). The person the request is about,
    when somebody else sent it, does not.
  - Files change only with the answers of a returned request: the ones not named again are removed. A request that was refused or
    withdrawn keeps its files with its answers; how long is the retention question (counsel).
  - `max_files` 1 to 10 per field, default 1, and 10 for the whole form (the limit of one record).
  - No file field on built-in types (leave, loans ...): everyone who sees the answers would open it. Their papers are slices 2 and 3.
  - 0050 also holds what slice 2 needs (`leave_types.paper_after_days`, permission `leave.paper.open`), because one number was given.
    Until slice 2 is merged that permission opens nothing.
- 2026-12-16 claude-backend: **slice 2, server built** on top of slice 1 (no further migration). Not compiled locally: CI is the evidence. Decisions:
  - `paper_after_days` is part of a leave type's version: a paper is required for MORE counted days than it says. Every type starts
    without the rule, as today. The rule holds for HR's requests on behalf too. It looks at one request: two short ones in a row are
    not added up (open, for the Owner if he wants it).
  - Everyone who sees the request sees only ATTACHED / BEING_CHECKED / UNUSABLE. Name and content: the employee himself and holders of
    `leave.paper.open` with him in scope (by default HR administrator and HR officer). The manager gets 403 on the list and 404 on a file.
  - A paper may come later, while the request is PENDING or APPROVED. The employee only adds; HR removes a wrong one, audited, also when the
    type requires one (HR answers for it).
  - A refused, withdrawn or taken-back request keeps its papers, closed to changes. How long: retention (counsel).
  - The name is in no request, trail, event, job or notice (test).
- 2026-12-17 claude-backend: **slice 3, server built** on top of slice 2, no migration. Decisions:
  - Both papers come after the record exists, so nothing is sent as `unsent`, and neither is required: the payout and the move do not wait.
  - Loan (`loan_paper`): opened and added by the employee and by HR (who may request, pay out or change loans for him); removed only with
    `loans.loan.manage`, never on one's own loan. A manager who sees the loan sees the number of papers. Closed loans: no change.
  - Move (`employment_change_paper`): the rights of the employee file, never on one's own record; closed when CANCELLED or FAILED.
  - Raise: pay changes only through the contract, and the contract row is replaced, so the paper belongs to the line in the history, which
    never changes (`employment_event_paper`, lines SALARY_CHANGE and CONTRACT_CHANGE). Saving a contract now names that line.
  - The employee does not see the paper of a move or raise: telling him is T-0200 slice 2.
- 2026-12-17 claude-web: **web of slices 1 and 2** on branch task/T-0208-web. Also locked: web/src/components/attachments/**, mocks. Decisions:
  - The one control stays the one control. New: a limit per field, "required" and an error like any field, files before their record exists,
    and who may remove. A photo is one press on a phone in all of them.
  - Files go up while the form is still open. "Review" and "Send" wait for a file that is on its way and say so; one still being checked may go.
  - A returned request lists its files first. Taking one out changes nothing until the request is sent again.
  - The preview and the test of the designer upload nothing. The test does not count a missing file as a mistake.
  - The field editor says who can open the files, and that a medical paper belongs in the leave request.
  - Leave type: "not needed / for more than N days / always". The rule stands under the type in the request form, before any date is chosen.
    For a type without a rule the paper is one press away. The form says who can open it: the employee and HR.
  - Tables and the approval page show only that a paper is there. The button to the files is for the employee himself and `leave.paper.open`.
- 2026-12-17 claude-qa: **slice 1 server (#484) reviewed (fast lane) → APPROVE, merged locally (noreply).** 0050 blob b67d7abd = claude-db
  sign-off; records/db-0050-0055 taken in. Checked in code + new tests (CI 18/18 green at 986b7827, nothing run locally: low memory):
  unsent seen by its sender only (`seen_by_kind` in list and every access); taken once in the submit/resubmit transaction under row locks,
  trigger allows unsent → record once and only QUARANTINED/CLEAN; sweep at register + 24 h 5 min removes an unsent file and purges its bytes;
  another person's or company's id → NOT_FOUND; open needs CLEAN; request files open only for who sees the answers (Attach/Remove always
  refused); per-person (30) limit under an advisory lock per membership. Non-blocking: q484-1..3 in T-0116. Card stays ACTIVE (slice 2, web).
- 2026-12-17 claude-qa: **slices 2 and 3 server (#488 + #497) reviewed (fast lane) → APPROVE, merged locally --no-ff (noreply).** Reading + git
  + CI (18/18 green at aff39c5c); nothing run locally. Manager: state only, 403 list / 404 file; employee adds, HR removes; loan paper never
  removed on one's own loan; people papers refuse own record. Non-blocking q497-1..4 in T-0116 (split requests pass the N-days rule; HR can remove
  the paper of his own leave). Review `reports/reviews/2026-12-17_claude-qa_PR-488-497_T-0208-s2-s3.md`. Card stays ACTIVE (web of slices 1 to 3).
- 2026-12-17 claude-web: **web of slice 3** on branch task/T-0208-web-s3. Decisions:
  - Loan page: a part "Signed paper" under the payout, for the employee and HR. It says that neither the payout nor the installments wait for
    it. A manager reads the number and who can open them; without a paper he sees nothing.
  - Move: the button stands on the card of the change, in the person's file and in the list of the company's changes.
  - Raise: after saving a contract the page asks for the paper of the decision, once. Later it is found at the line in the history.
  - Nobody is offered to add a paper in his own file. The dialog says that the employee does not see it from his account.
- 2026-12-17 claude-qa: **web of slices 1 to 3 (#510 + #515) reviewed (fast lane) → APPROVE, merged locally --no-ff (noreply).** Reading +
  CI (ci-gate green at 202e518a, node + e2e green); nothing run locally (low memory, no node_modules). Manager: badge / count only, no list
  request and no name (LeavePaperCell, RecordPapers `mayOpen=false`); open link only for `ready` (clean); `paper_after_days` always in the
  version input (null / 0 / N); files per field under their own random `unsent` owner id; form kept on a refused file; no ids shown; audience
  said in ar/en before sending. Non-blocking q515-1..3 in T-0116. Merge conflict in `web/src/mocks/mockApiClient.ts` kept both (papers links +
  custody `withRequests`). All slices merged → card to done/.
