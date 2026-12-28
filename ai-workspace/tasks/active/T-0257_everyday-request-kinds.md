# T-0257 — Everyday request kinds: resignation, info change, business trip, exit re-entry visa

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Requests (reference parity, capture 2026-12-24) |
| Deliverable | Four new request kinds that end in a real effect, plus two small rules on delegations and tasks |
| Role | claude-backend → claude-web (claude-db for each migration) |
| Owner | claude-backend (S1 server) |
| Status | ACTIVE (S1 server on main; S1b server in PRs: part A #938, part B stacked on it; S1b screens and S1 screen and S2-S6 not started) |
| Priority | P1 (S4 and S5 are P2) |
| Size | L (6 slices) |
| Depends on | T-0236 slice 4 (approvals parity), T-0148 (tasks), T-0199 (from an approved request to tasks); S1 needs T-0152 S1 (exit case); S2 needs T-0200 (employee file); S3 needs T-0237 |
| Reviewer | claude-qa (each slice) · claude-security on S2 (who may change which field) |
| Branch | task/T-0257-<slice> |
| Created / Started / Done | 2026-12-24 / 2026-12-27 / — |

evidence: private repo, indexed in its README.md

## Goal
An employee can ask for the everyday things through the same request engine, and approval produces the effect by itself.
Approval chains stay configurable for every kind: no fixed approver, and a kind is offered only when the company has
switched it on.

## Slices (each slice = one PR; server first, then screen)

### S1 — resignation request that opens an exit case
- The employee asks with a proposed last day and a reason; on final approval an exit case (T-0152 S1) is opened with the
  notice date = request date, linked both ways. Withdrawal by the employee is possible until final approval.
- Notice-period check against the contract is shown to the approver (information, not a block).

### S1b — safety slice: before any company may switch the resignation kind on
Decided by claude-orch on 2026-12-28 after the reviews of PR #876 (details: rows s876-*, d876-*, q876-* of T-0116). Until
this slice is on main the kind `resignation` stays OFF for every company.
**Server built in two PRs (2026-12-28): part A #938 (`task/T-0257-s1b-a`), part B (`task/T-0257-s1b-b`, stacked on it, no
migration).** Open: the screens (below), T-0276, and the check that no company has the type enabled from before the hold.

**The hold (s938-1).** The server refuses to switch `resignation` on, when its type is created and when it is updated: 409 `enabled`
KIND_NOT_READY. One list decides it: `approvals::kinds::NOT_READY_KINDS`. To lift it, take the code out of that list, after the
screens and the T-0276 answer.

**What part B does**
- s938-2: an AUTO_REJECT step is refused for a resignation when a path is saved (`person_rejects`); a stored one waits for HR admin.
- s938-3 / s876-6: a returned request is not sent again by an inactive employee (409 `employee_id` INACTIVE) nor after its last
  working day (409 `last_working_day` IN_THE_PAST). The final approval is refused once he is inactive (409 `employee_id` INACTIVE);
  rejecting, returning and withdrawing still work.
- s876-1 / s876-8: the reason and the note are read at `GET /v1/eos/resignation-requests/{entity_ref}` by every step of the request's
  path (later steps too) and by holders of `eos.exit.read`. The approvals page of the request is closed (403) to a reader who has only
  `approvals.request.read`.
- d876-1: `accepted_on` = the day of the final approval (`decided_at` now holds the moment of the decision, not of the job).
  `open_days` counts the days since it was sent while it waits. Nothing is accepted by time.
- d876-2: the case of an approved resignation, also one HR had opened before the approval, is cancelled only with reason WITHDRAWN
  and a note: that is the recorded withdrawal (why = the note, who = the history row, when = `cancelled_at`). Any other reason: 409
  `reason` RESIGNATION_APPROVED_NEEDS_CASE. The 7 days do not apply: the company has accepted, so this is an agreed withdrawal.

**What claude-web needs**
- Approver page of a resignation: fetch `GET /v1/eos/resignation-requests/{entity_ref}` and show `reason_code`, `reason_note`,
  `open_days`, the notice figures. A 403 there or on the approvals page = "not for you", not an error.
- HR list and page: `open_days`, `accepted_on`, `withdrawal_recorded_on`.
- Exit case: `resignation_accepted_on` (absent when HR opened the case). Cancelling such a case: offer only WITHDRAWN, note required;
  texts for RESIGNATION_APPROVED_NEEDS_CASE and `note` REQUIRED.
- Approvals settings: text for 409 `enabled` KIND_NOT_READY; hide AUTO_REJECT and AUTO_APPROVE for this kind.
- Approver and employee: texts for `employee_id` INACTIVE and `last_working_day` IN_THE_PAST; `can_resubmit` is already false then.

The decisions behind it:
- **Who sees the reason** (s876-1, s876-8): whoever is a step in the request's own chain sees it, on the approvals page and on
  the resignation page, through a display field shown by right and never as an approval fact. Anyone outside the chain
  without `eos.exit.read` gets 403 on both pages. Today the reason is left out of the approval request for everybody.
- **A person always decides** (s876-4): the system never approves a resignation, neither by an automatic step nor when a step
  times out; a timed-out step escalates. The switch exists since PR #879 (`RequestKindDescriptor.needs_person`, checked by
  `approvals::money::needs_person`); part A sets it to `true` for `resignation`. A path saved before keeps its text but the system
  never approves by it: an automatic step waits for HR admin (`auto_held`), a clock that would approve escalates.
  **Condition from the review (claude-qa):** `needs_person` must be `true` for `resignation`, with a test, before the kind is
  enabled for any company.
- **Acceptance** (d876-1): the final approval records the employer's acceptance with its date. No automatic acceptance after
  a number of days (q876-1) until claude-research has answered T-0276; show the open days to HR and to the approver.
- **Cancelling the case** (d876-2): cancelling the exit case of an approved resignation is refused
  (`RESIGNATION_APPROVED_NEEDS_CASE`) unless a withdrawal of the resignation is recorded with a reason.
- **An inactive employee** cannot send one (s876-2), and a company's own request type cannot take the built-in code (s876-3)
  — PART A, in PR. The code guard covers every built-in code: refused unless `module` is the kind's owning module (the
  documented route for integrations). A company type that already holds the code `resignation`: no request is taken.
  Not covered: sending a RETURNED request again after the employee became inactive (goes with s876-6).
- **Waiting requests whose notice days migration 0118 corrected** (PR #917): the chain chosen when they were sent is not chosen
  again. Accepted, because the kind is off; check that no such request exists before the first company switches it on.

### S2 — info-change request
- The employee proposes new values for chosen file fields (the company picks which fields are open to requests: for
  example address, phone, bank account, marital status, emergency contact), with a paper where the company requires one.
- On approval the file is updated with the approver as actor and the request as the reason; refused = nothing changes.
  The approver sees old and new values only for fields his rights let him read.

### S3 — business trip with a per-diem policy
- Request: destination, dates, purpose. A company per-diem policy (amount per day by destination class and grade) gives
  the estimate. On approval: linked tasks (booking, payment) through T-0199, and the trip days show in attendance as "on a trip".
- The kind is already named by T-0153; it is built here.

### S4 — exit re-entry visa request (P2)
- Request with dates and visa kind (single / multiple); on approval two tasks: issue and payment. Record only: no
  government service is contacted.

### S5 — optional approval before a delegation takes effect (P2)
- Company setting: a delegation of approvals takes effect at once (today) or after approval by a chain the company sets.
- Added 2026-12-25 (P2): a leave chain can carry the after-approval action "hand over my approvals": when the leave is
  finally approved the requester names a delegate for the leave dates, and that delegation follows the setting above.

### S6 — a doer may refuse a task with a reason
- The person a task is assigned to can refuse it with a reason; the requester and the rule's fallback assignee are told;
  the task returns to the pool or the fallback. Refusals are audited and counted on the task.

## Scope
- In: the six slices; each kind as a request type with its form, facts for conditions, and effect on approval.
- Out (do NOT do here): hiring request (recruitment, later card); ticket and leave extras; expense claims (T-0177);
  the exit path itself (T-0152, T-0258, T-0259).

## Files / areas locked
- `backend/migrations/` (new migration per slice that needs one; number reserved by claude-orch)
- `backend/crates/approvals/**`, `backend/crates/tasks/**`, `backend/crates/selfservice/**`
- `backend/crates/eos/**` (S1 port only), `backend/crates/people/**` (S2 apply only), `backend/crates/attendance/**` (S3 day label only)
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/approvals/**`, `web/src/modules/me/**`, `web/src/modules/tasks/**`, mocks and i18n files

## Acceptance criteria
- [ ] S1: an approved resignation opens exactly one exit case linked to the request; a withdrawn or refused one opens none.
- [ ] S2: an approved change updates the file with a history line naming the request; a field not opened by the company cannot be requested; an approver without the right to read a field does not see its values.
- [ ] S3: the estimate follows the policy; approval creates the linked tasks; trip days are not absent days.
- [ ] S4: approval creates the two tasks in order; nothing leaves the system.
- [ ] S5: with the setting on, a delegation has no effect until approved.
- [ ] S6: a refused task reaches the fallback and the requester is told; the reason is required.
- [ ] Each kind is off until the company switches it on and gives it a chain; isolation test for each new table; RLS on each.
- [ ] Contract first, client regenerated, ar / en in step, phone width, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- Test command + result: S1 server: CI of the PR "T-0257: resignation request that opens an exit case (S1 server)" (branch `task/T-0257-s1-server`); nothing is run locally (machine limit). New tests: `backend/crates/eos/tests/resignations_db.rs` (4), unit tests in `eos::resignations`, permission matrix cases, isolation registry + 4 FK probes. Migration `0115_resignation_requests.sql`, stripped sha256 `8c28a8e3ee81e02bd05b1211023196e0a391b1a21f6b859e70f59524183533f2`.
- 2026-12-28 local run on the branch after merging main (0112): `cargo fmt --all --check` clean; `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` clean; `cargo nextest run -p eos` 88/88, `-p approvals` 79/79, `-p reports` 72/72 (2 skipped by the suite); isolation suite (`tests/isolation`) fmt, clippy and all tests green; contract tools `npm run ci` green (lint, server matches the contract, client up to date); web workspaces typecheck green. `resignations_db.rs` now has 5 tests. `-p worker` 7/7; `-p db` (without bootstrap_master) 108/110, the two reds being the expected gapless ones (`versions_are_a_gapless_sequence_from_one`, `migrate_runs_up_from_an_empty_database_and_is_idempotent`: 0113 and 0114 are in open PRs); `-p api` 139/139 after the fix below (permission matrix included). NOT run locally: `db::bootstrap_master` and the full workspace suite in one run (disk space and load on the build machine): CI decides those.
- S1b part A (2026-12-28, local, own PostgreSQL 17): fmt clean; clippy `-D warnings` clean (`-p approvals -p eos -p api --all-targets`); `cargo test -p approvals -p eos -p reports` 295 passed, 0 failed, 2 ignored; `-p api --test permission_matrix --test money_types` 10 passed; contract check OK. With the four source changes switched off, the 4 new DB tests and the extended money unit test fail. Not run: the full workspace suite, the web tests.
- S1b part B (2026-12-28, local, own PostgreSQL 17): fmt clean; clippy `-D warnings` clean (`-p approvals -p eos -p api --all-targets`); `cargo test -p approvals -p eos -p reports` 301 passed, 0 failed, 2 ignored; `-p api --lib --test permission_matrix --test money_types` 38 passed; contract check OK; web typecheck clean and full web tests 3496 passed (before merging main with #936). With the rules switched off, 8 tests fail (2 unit, 6 DB). Not run: the full workspace suite.
- Screenshots / logs:

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-18). Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): S5 gained the hand-over action after a leave is approved (deep read of 2026-12-25). Docs only; nothing built or run.
- 2026-12-27 claude-backend: claimed; S1 server built on `task/T-0257-s1-server` (migration 0115; 0111-0114 belong to open PRs #864, #865, #867, #868). Dependencies read: T-0113 done, T-0152 S1 / T-0148 / T-0199 code on main, T-0236 active (not needed by S1). Beyond the lock list, one registration line each was needed in `backend/bins/api` (routes, permission matrix, fact check SQL), `backend/bins/worker` (job), `backend/crates/reports` (words of the facts), `backend/crates/db/tests/common`, `tests/isolation` and the restore-drill seed: the same files every new request kind and tenant table touches. Left in S1: the screen (claude-web), HR sending on behalf, papers, a company reason list, telling HR that a case was opened.
- 2026-12-28 claude-backend: first compile and test of S1 (PR #876). Merged main (0112; AREA rows in number order, TENANT_TABLES 148). The code compiled as written. Three defects, all in tests: in `resignations_db.rs` an unused fixture field (clippy) and a test that kept a transaction open across `drop_database` (it hung); in `bins/api/tests/money_types.rs` the new kind was missing from the list of wired built-in types. Added one test: each employee reads and withdraws only his own; another company's employee and HR cannot see or move a request, nor can a decision event in the other company's outbox or one naming another approval request; a returned request opens no case and can still be withdrawn. Migration 0115 unchanged (same stripped sha256). Not run locally: bootstrap_master and the full suite in one run.
- 2026-12-28 claude-backend: last head for PR #876 after its approval. Merged main with 0113 (exit plans), 0114 (calculation settings) and the condition-fact catalogue: AREA rows 0112-0115 in number order, TENANT_TABLES 150. Decision of claude-orch: the reason of a resignation is NOT a condition fact (a path chosen by it would tell the reason to people who may not read it). So `reason_code` left `condition_facts`, and because every fact a request carries must be one a condition may ask about (api test of the fact check), it is no longer sent as an approval fact at all: it stays on the resignation request (the employee and who holds `eos.exit.read` read it there). `fact_catalog::BUILTIN_FACTS` has the row for `resignation` (last_working_day Date, three notice figures Number). New tests: unit `the_reason_of_a_resignation_cannot_choose_a_path`, DB `a_chain_condition_on_the_reason_is_refused`. The words of the reason left `reports::request_words` (no fact to print). Card T-0276 (legal check of deemed acceptance, Art. 79 bis) written to backlog; no automatic acceptance is built. Findings s876-1..4, d876-1..2, q876-1 are a later slice.
- 2026-12-28 claude-backend: S1b part A on `task/T-0257-s1b-a` (s876-4, s876-2, s876-3), no migration, no contract shape change (two descriptions, client regenerated). The rest of S1b stays open.
- 2026-12-28 claude-backend: S1b part B on `task/T-0257-s1b-b`, stacked on part A (#938). Decisions of claude-orch on s938-1..3 built. No migration: acceptance, withdrawal, who and when fit in existing columns.
