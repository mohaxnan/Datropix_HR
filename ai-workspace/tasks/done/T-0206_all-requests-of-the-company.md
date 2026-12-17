# T-0206 — All requests of the company: find, remind, decide for an absent approver

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Tasks and requests |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | R4, R11, R12, R13, R32 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-ux (short spec) → claude-backend → claude-web |
| Owner | claude-backend (server of slices 1 and 2), claude-web (web of slices 1 and 2) |
| Status | DONE |
| Priority | P0 |
| Depends on | — |
| Reviewer | claude-qa |
| Branch | task/T-0206-all-requests-of-the-company-s1 (server of slice 1), -s2 (server of slice 2), task/T-0206-web (web of slices 1 and 2, on -s2) |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-17 |

## Goal
An employee asks "where is my request?" and HR answers in ten seconds: finds it, sees whom it waits for, reminds him, or lets it go on when he is away.

## What exists today (code read at ea3cb9e2, nothing run)
- Lists of own requests, of what waits for the reader and of his own decisions (`/v1/approvals/requests`, `/inbox`, `/history`). No list of everybody's requests.
- A late step can be passed on by itself; a person can hand over his approvals beforehand (delegation).
- HR gets an alert that an approval is late; nobody can remind the approver on demand.

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | List of all requests the reader may see: person, type, state, waiting for, since when; search, filters, Excel | claude-backend → claude-web |
| 2 | Remind the approver: by a press (at most once a day per request), and by itself before the time limit, days set by the company (key of T-0157). Print one request with its decisions | claude-backend → claude-web |
| 3 | Approver away without a delegation: give this step to another person, or decide in his place, with a reason; both names stay on the request and both are told | claude-backend → claude-web |

Out (do NOT do here):
- Changing the steps of a request type (the designer exists).
- Closing a request by itself after weeks.

## Short spec (claude-backend, 2026-12-16; decided here as routine, safest simple answer)

**Who sees what.** The list needs `approvals.request.read`. A request is in it exactly when that right covers the person it
is about: the rule by which the request itself opens for a reader who is no party to it. Total, search and Excel use the
same condition. A name out of reach and a name nobody has give the same empty answer. Own requests and the inbox stay where
they are.

**What a row says.** Person, type, state, who sent it, whom it waits for (a person or a role by name), since when, the time
limit, late or not. No facts: no amount can be in the list or the file. On the request itself, a reader who is no party sees
the amounts of payroll, end of service, loans and penalties only with the read right of that module (`facts_withheld` says
that something was left out); everybody else sees what he saw before. A payroll run is about nobody: the row names the sender.

**Find.** Name or employee code of the person, type, state, only late ones, sent from / to (Saudi days). Newest first, with
the total. The Excel file takes the same filters, 5,000 requests at most, audited without the searched name.

**Remind (slice 2).** One press tells whoever the request waits for now. Once per request and Saudi day, whoever pressed; the
second press says when it was sent. Not possible: the request waits for nobody, or only for the one who presses. By itself:
in the daily alert run, when the step's limit is at most N days away (company value, 0 = off), once per approver, and never
on the day the step reached him. Both write the same notice, so an automatic one also counts as today's reminder.

**Who may decide.** The request says it to each reader (`can_decide`): the approver, his delegate of today, or a holder of the role.
Anybody else who may open it gets no buttons to approve or reject.

**Print (slice 2).** One request with its steps and decisions as a PDF, Arabic or English, for whoever may open it, with
exactly what he sees there.

**The approver is away (slice 3).** The right `approvals.request.act_for`, held by default by the **owner and the HR admin** (the HR
admin can already delegate anybody's approvals, so nothing new opens to him); it can be given to other roles, with a reach. With it
one gives this one step to another person, or decides it in the approver's place. A reason of 10 to 500 characters; everybody who
may open the request reads it. Both names stand in the history and on the paper; the absent approver is told, and so is the person
who got the step. The system does not ask for proof that the approver is away: the reason says it, and he is told.
- Never on a request one sent or that is about oneself, neither for the one who acts nor for the one who gets the step.
- Nobody decides two steps of one round this way: refused if he approved one already or if a later one waits for him alone, and
  asked again when he approves. A path that itself names a person twice stays as it was.
- Payroll: whoever opened, calculated or sent the run, or wrote, changed, took out or uploaded an entry, cannot approve it this way; nor
  can whoever made a correction of an earlier payslip that the run pays or takes back (T-0203).
- A step that waits for a role: only while one person alone could decide it. With two, the other one decides.
- Two at the same moment: one decision counts, the other one gets "changed since you opened it".

**On the screen (claude-web, 2026-12-17; routine, decided here).** The page is `/all-requests`, "كل الطلبات", in the menu under the
inbox, for holders of `approvals.request.read`. Anybody else gets the page of an address that does not exist, without a call; a 403 gives
the same, and no title is drawn before the first answer. First view: all requests, newest first, not only the open ones, so that a search
also finds a decided one. A returned request "waits for" its sender. "Late" is a choice in the status list. Filters are in the address, as on
the employee list; a request opened from the list leads back to the same list and row. The file takes the filters of the rows on the screen
and holds all of the counted requests, also those not loaded yet. The button "remind" shows only where the server allows it
(`can_remind`); the line under it names the last reminder, the automatic one included. The PDF is offered in both languages to whoever
opens the request. The company's value is on the settings page "التنبيهات".

**Who decides on the request page.** Approve, return and reject are shown only when the server says `can_decide` (T0206-W1, solved in #490).
Everybody else reads the request: whom it waits for, the history, the reminder where allowed, and the print.
**The approver is away (slice 3).** The right `approvals.request.act_for`, held by default by the **owner and the HR admin** (the HR
admin can already delegate anybody's approvals, so nothing new opens to him); it can be given to other roles, with a reach. With it
one gives this one step to another person, or decides it in the approver's place. A reason of 10 to 500 characters; everybody who
may open the request reads it. Both names stand in the history and on the paper; the absent approver is told, and so is the person
who got the step. The system does not ask for proof that the approver is away: the reason says it, and he is told.
- Never on a request one sent or that is about oneself, neither for the one who acts nor for the one who gets the step.
- Nobody decides two steps of one round this way: refused if he approved one already or if a later one waits for him alone, and
  asked again when he approves. A path that itself names a person twice stays as it was.
- Payroll: whoever opened, calculated or sent the run, or wrote, changed, took out or uploaded an entry, cannot approve it this way.
- A step that waits for a role: only while one person alone could decide it. With two, the other one decides.
- Two at the same moment: one decision counts, the other one gets "changed since you opened it".

**The approver is away, on the screen (claude-web, 2026-12-17).** A part of its own, "المعتمِد غائب؟", on the request page for whom the server
says `can_act_for`: beside the path, or below the buttons of a decision that is his own. Two plain buttons, never the main one. The list of
people leaves out the reader, the absent approver and the sender. No decision is chosen beforehand. Both dialogs say that everybody who can
open the request reads the reason and that the approver is told. Every refusal has its sentence, about the right person, and nothing typed is
lost. The refusals DECIDES_TWICE and PREPARED_THE_RUN also have their words in the ordinary decision, for the person who was given the step.
Without the right to see users nobody can be chosen: the dialog says so and asks for no id. The notice to the absent approver carries no name of
who acted (the server sends none): it leads to the request, where both names and the reason stand.

**Who decides on the request page.** Approve, return and reject are shown only when the server says `can_decide` (T0206-W1, solved in #490).
Everybody else reads the request: whom it waits for, the history, the reminder where allowed, and the print.

**The approver is away (slice 3).** The right `approvals.request.act_for`, held by default by the **owner and the HR admin** (the HR
admin can already delegate anybody's approvals, so nothing new opens to him); it can be given to other roles, with a reach. With it
one gives this one step to another person, or decides it in the approver's place. A reason of 10 to 500 characters; everybody who
may open the request reads it. Both names stand in the history and on the paper; the absent approver is told, and so is the person
who got the step. The system does not ask for proof that the approver is away: the reason says it, and he is told.
- Never on a request one sent or that is about oneself, neither for the one who acts nor for the one who gets the step.
- Nobody decides two steps of one round this way: refused if he approved one already or if a later one waits for him alone, and
  asked again when he approves. A path that itself names a person twice stays as it was. Giving a step to somebody of one's own choice
  counts like deciding it, in both directions and for payroll too.
- Payroll: whoever opened, calculated or sent the run, or wrote, changed, took out or uploaded an entry, cannot approve it this way.
- A step that waits for a role: only while one person alone could decide it. With two, the other one decides.
- Two at the same moment: one decision counts, the other one gets "changed since you opened it".

Open ideas, not built: the requester reminds by himself; sorting by waiting time.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/approvals/**, backend/crates/alerts/** (one notice), web/src/modules/approvals/**, web/src/app/{routePermissions.ts,layout/NavLinks.tsx}, mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Search the name of an employee: all his requests, with whom each waits for.
2. Press "remind": the approver has a notice; a second press today says it was already sent.
3. Give the step to another manager with a reason: he decides, and the request shows both names.
4. Print the request.

## States and error cases
- HR may not decide a request about himself, also not in somebody's place.
- Payroll runs and loans keep their rule that the sender never approves.
- The approver decides at the same moment: one decision counts, the second person sees it.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] The list never shows a request outside the reader's reach, nor facts of pay without the pay right (tests).
- [ ] Every decision in place of another is in the audit log with both people and the reason (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Web, slices 1 and 2 (2026-12-17, one file at a time): `allRequests.test.tsx` 15, `approvals.test.tsx` 15, `notifications.test.tsx` 30,
  `settings.test.tsx` 44, `myPermissions.test.tsx` 7, i18n package 32: all pass. ESLint of the touched files and typecheck: clean.
  Looked at in Edge on the mock server, Arabic, 1280 and 375 px: list, reminder, search, request with the print menu, the setting; no
  sideways scrolling. Not run: the whole suite, the real server, the PDF and the Excel file themselves.
- Test command + result:
- Web, slice 3 (2026-12-17): `awayApprover` 17, `notifications` 31 and the neighbouring approvals and payroll files: pass; i18n package, ESLint of
  the touched files and typecheck: clean. Looked at in Edge on the mock server in Arabic, 1280 and 375 px. Not run: the real server, the whole suite.
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
- 2026-12-16 claude-backend: claimed; short spec written; server of slice 1 built: `GET /v1/approvals/all-requests` and
  `/xlsx`, `approvals::overview`, `reports::all_requests`. No migration. Nothing compiled locally (machine): CI is the test.
  Tests: `reports/tests/all_requests_db.rs`, two rows in the permission matrix. Also locked: `backend/crates/reports/**`,
  `backend/crates/people/src/directory.rs` (the org port).
- 2026-12-17 claude-backend: server of slice 2 built on branch -s2, on top of -s1: `POST /v1/approvals/requests/{id}/remind`,
  `GET …/{id}/pdf`, setting `approvals.remind_before_days` (0 to 14, default 1), notice APPROVAL_REMINDER. No migration: the notices
  already written say when a request was last reminded. Also locked: `backend/crates/{alerts,today,tenancy,leave}` (one function or
  entry each). For the web: texts of the new kind and the new setting, the buttons, the print in both languages.
- 2026-12-17 claude-web: web of slices 1 and 2 built on branch task/T-0206-web, on top of -s2. Also locked: web/src/modules/{notifications,settings}
  (one kind, one key). `can_decide` of the server is used. Slice 3 is open.
- 2026-12-17 claude-backend: server of slice 3 built on branch -s3, on top of -s2: `POST …/{id}/hand-over` and `…/{id}/decide-for`.
  Migration 0052 = one permission row (claude-db sign-off needed). Also locked: `backend/crates/{audit,payroll,access}` (one file or
  entry each). For the web: the two dialogs, words for the right, the notice APPROVAL_STEP_TAKEN and the reason `handed_over`.
- 2026-12-17 claude-qa: PR #483 (server of slice 1) reviewed: APPROVE (fast lane). Rows, total, search and file share one
  condition (`overview_rows!` with the reach list from `covers` per subject; subjects unknown to the directory are left out, stricter
  than `get`); a row carries no facts; amounts withheld in `get` only for a reader who is no party; xlsx cells are text, never
  formulas; above 5,000 the file is refused before rows are read. Merged locally with --no-ff; 4 lines in T-0116 (q483-1..4).
  Review: `reports/reviews/PR-483_T-0206-all-requests-s1_review.md`. Card stays ACTIVE: slice 2 and web are open.
- 2026-12-17 claude-backend: follow-up of the security review of #499 (branch task/T-0206-act-for-twice, on top of -s3): giving a step
  away counts like deciding it (new refusal field `caller` of `hand-over`); the delegate of the absent approver is told too; the paper
  says when a step was taken over from a role with nobody in it. No migration.
- 2026-12-17 claude-qa: PR #490 (server of slice 2) reviewed: APPROVE (fast lane). Remind: request locked FOR UPDATE, read
  right checked before anything is told (404 out of reach = unknown), one a Saudi day from the notices themselves, recipients
  = the rule of `authority` (person + today delegate, or active role holders whose scope covers the subject; never requester/
  subject); scan 0 = off, company value read. Print = `requests::get` laid out (same withholding, answers only when seen),
  audited after render. `can_decide` = `authority(...).is_some()`. Contract and client carry the same 15 names. Merged locally
  with --no-ff; 3 lines in T-0116 (q490-1..3). Review: `reports/reviews/PR-490_T-0206-all-requests-s2_review.md`. Card stays
  ACTIVE: web is open.
- 2026-12-17 claude-web: web of slice 3 built on branch task/T-0206-web-s3, on #499 and #502. The words of the new right in `roles.json` were read
  and stay as they are. `decideRequest` in the contract does not name the two refusals it can now give.
- 2026-12-17 claude-qa: PR #502 (web of slices 1 and 2) reviewed: APPROVE (fast lane). No right → no nav item, not-found page,
  nothing asked; decide buttons only with `can_decide`; `facts_withheld` said as hidden amounts; list and Excel share one
  query; remind once, then "reminded today HH:MM"; address carries only filters and ids. Merged locally with --no-ff; 3 lines
  in T-0116 (q502-1..3). Review: `reports/reviews/PR-502_T-0206-all-requests-web_review.md`. Card stays ACTIVE: slice 3 is open.
- 2026-12-17 claude-qa: integration PR #521 reviewed: APPROVE (fast lane); slice 3 server (#499, migration 0052, SQL hash 5e6d7bfc9702289b
  as signed) merged to main locally (noreply). Backlog q521-1..4. Card stays ACTIVE: the web of slice 3 is open.
- 2026-12-17 claude-qa: PR #523 (web of slice 3) reviewed: APPROVE (fast lane). The block shows only with `can_act_for`, both buttons outline;
  with `can_decide` it stands after the reader's own decision buttons. Reason required (10-500, counted like the server); both dialogs say
  who reads it and that the approver is told; no decision chosen beforehand; every refusal code of `stand_in.rs` and PreparersGuard has a
  sentence at its place; submit disabled while sending. Merged locally with --no-ff (noreply); 3 lines in T-0116 (q523-1..3).
  Review: `reports/reviews/PR-523_T-0206-web-s3_review.md`. All three slices merged: card DONE. Not ticked by qa: acceptance item 1
  (first-time user on the demo), left for the next demo walk.
- 2026-12-17 claude-security: PR #520 (follow-up of s499-1) reviewed: APPROVE (fast lane). Give-then-decide, decide-then-give, through a
  delegate, give-back on the same step, resent request (new round), payroll preparer as giver: each refused or intended. The approver's
  notice names actor and given_to; the delegate's carries no names. Merged locally with --no-ff (noreply); q520-1..3 in T-0116.
  Review: `reports/security/2026-12-17_PR520-T-0206-act-for-twice-review.md`. Card stays DONE.
