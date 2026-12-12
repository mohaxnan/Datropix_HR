# T-0136 — HR never reads the investigation notes on his OWN violations

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (shadow mode) |
| Deliverable | follow-up of T-0131 — backlog decision t131-2 (claude-orch, via claude-qa review of PR #331) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | REVIEW |
| Priority | P1 (personal data shown to the wrong reader) |
| Depends on | T-0124 (discipline), T-0131 (employee view) |
| Reviewer | claude-qa or claude-security (FAST LANE, one round) |
| Branch | be/t0136-own-violation-notes |
| Created / Started / Done | 2026-12-12 / 2026-12-12 / — |

## Goal
A user who holds the discipline HR permissions and whose own membership is linked to an employee record could
read the investigation notes on his OWN violations through the HR endpoints (T-0131 only closed that path for
callers WITHOUT `discipline.violation.record` on themselves). Hide the notes on every HR response when the
violation's employee is the caller's own employee; everything else unchanged.

## Scope
- In: one shared server function in the discipline crate applied to every response carrying `Violation`
  (`POST /v1/discipline/violations`, `GET /v1/discipline/violations/{id}`, `GET /v1/discipline/violations` with
  and without `employee_id`); contract field nullable; client; web detail line (AR + EN); DB test; check (3).
- Out: blocking self-record / self-cancel (report only, below); manager scope (unchanged per t131-2).

## Files / areas locked
- backend/crates/discipline/src/violations.rs, backend/crates/discipline/tests/custody_discipline_db.rs
- contracts/openapi.yaml (`Violation.investigation_notes` only), packages/api-client/src/schema.d.ts (same field)
- web/src/modules/discipline/{ViolationsPages.tsx (detail notes section), discipline.test.tsx}
- packages/i18n/locales/{ar,en}/discipline.json (`detail.notesHidden`, `record.error.ownRecord`)
- Extension: backend/crates/approvals/src/{lib.rs,requests.rs} (cancel guard hook only), backend/crates/discipline/src/lib.rs,
  backend/bins/api/src/routes/approvals.rs (`engine` wiring), web/src/modules/approvals/RequestDialogs.tsx (CancelDialog),
  web/src/modules/discipline/{disciplineModel.ts,disciplineModel.test.ts}, packages/i18n/locales/{ar,en}/approvals.json
  (`detail.ownPenaltyCancel`)

## Decisions (claude-backend, recorded per Owner "speed" rule)
1. **One function decides:** `discipline::violations::hide_own_notes(tx, caller, &mut [Violation])` resolves the
   caller's own employee (`people::directory::employee_of_membership`, the T-0131 approach) once per request and
   sets `investigation_notes = None` on that employee's rows. `record`, `get` and `list` all call it; no other
   response carries the notes (the decision is a worker job with no response; `reports` and `reporting.rs` do not
   select the notes; `/v1/me/violations` uses `MyViolation` without the field).
2. **Contract:** `Violation.investigation_notes` stays in `required` but becomes `string | null` (the codebase's
   pattern for `Option` fields, `schema(required = true)`). The DB column is NOT NULL, so `null` means exactly
   "hidden because it concerns you"; no extra flag field. HR without an employee link and other employees' rows:
   unchanged.
3. **The T-0131 gate stays** (`forbid_self_read`: own violation through HR views needs `violation.record` on
   oneself); this card adds the redaction on top, so the self-reader who passes the gate still gets no notes.
4. **Recording on oneself:** the response also hides the notes the caller just typed (consistent rule: no
   response about his own violation carries them).
5. **Web:** detail page shows `detail.notesHidden` (one muted line) when the notes are `null`. Client
   `schema.d.ts` edited by hand to the generator's format (no node_modules here; CI `contract` job checks it).

## Check (3) — can the same user act on his own violation? (REPORTED, NOT CHANGED)
- **Record on himself: POSSIBLE.** `record` needs `discipline.violation.record` on the employee; an HR role with
  scope ALL covers its own employee record. (The DB test records one to prove it.)
- **Edit: NOT POSSIBLE** — there is no edit endpoint; the recorded violation is frozen (DB triggers).
- **Approve / reject: NOT POSSIBLE** — approvals `decide` excludes the requester AND the subject (spec §6,
  `Parties::is_excluded`); the subject is the violation's employee.
- **Cancel: POSSIBLE.** `approvals::requests::cancel` lets the requester cancel his own request, and anyone with
  `approvals.request.cancel_any` whose scope covers the subject cancel it — there is no subject exclusion. So an HR
  user linked to an employee can cancel a pending penalty request ABOUT HIMSELF (recorded by a colleague), which
  ends the violation as CANCELLED. → for claude-orch to decide (proposed: exclude the subject from `cancel_any`,
  and refuse `record` on one's own employee record).

## Extension (orch decision 2026-12-12, Owner delegation — conflict of interest): BLOCK self-record + self-cancel
Decision by claude-orch: (a) nobody records a violation on his own employee record; (b) nobody cancels the
approval request of a violation about himself, on every path; other HR users and the owner still cancel; the owner
is bound too when he is the employee concerned. Implemented (claude-backend defaults):
6. **Record / preview:** `violations::forbid_own_record` after the permission check in `record` AND `preview` →
   400 `VALIDATION_FAILED`, detail `employee_id` / `OWN_VIOLATION_RECORD` (preview too, so the dialog never shows
   a penalty it cannot save). Own employee = `people::directory::employee_of_membership` (same as T-0131).
7. **Cancel — generic hook in the engine:** the approvals engine had no hook, so the smallest generic one was
   added: `approvals::CancelGuard` (trait, sync, sees `CancelAttempt` = type code, subject ref, subject
   membership, caller membership; no PII) + `Approvals::with_cancel_guard`. `requests::cancel` runs every guard
   after the permission check, before any write, for requester AND `cancel_any` callers. With no guard the
   behaviour is byte-for-byte the old one (no extra query) → leave, loans, letters, payroll, EOS, attendance
   unchanged.
8. **The rule lives in discipline:** `discipline::OwnPenaltyCancelGuard` refuses only `discipline_penalty`
   requests whose subject membership is the caller → 403 `FORBIDDEN`, detail `request_id` /
   `OWN_VIOLATION_CANCEL`. The subject's membership is read LIVE through the org directory at cancel time (falls
   back to the one stored at submit), so a link added after the violation was recorded is honoured.
9. **Every path:** the only cancel service is `approvals::requests::cancel`; the only HTTP path is
   `POST /v1/approvals/requests/{id}/cancel`, whose engine (`routes/approvals.rs::engine`) now folds
   `cancel_guards()` = [discipline]; discipline's own engine carries it too. Unit test in the api pins the wiring.
10. **Web:** discipline record dialog maps `OWN_VIOLATION_RECORD` to the employee field (`record.error.ownRecord`);
   the approvals cancel dialog shows `detail.ownPenaltyCancel` on `OWN_VIOLATION_CANCEL` (AR + EN). The cancel
   button is already shown only to the requester; for a penalty the requester is the recorder, who after (6)
   can never be the subject → no extra hiding needed (the page has no "my employee id" to compare).
11. No migration, no contract change (error details are free-form codes; no utoipa text changed).

## Acceptance criteria
- [x] own violation: notes `null` on get, list by employee, company list, record response (test
      `hr_never_reads_the_notes_on_his_own_violations`).
- [x] another employee's notes visible to the same HR user (same test).
- [x] HR user with no employee link sees all notes (same test + `discipline_end_to_end`).
- [x] tenant isolation unchanged (same test: other tenant 404 / empty list).
- [x] contract + client nullable; web detail line AR + EN with a test.
- [x] own record / preview refused `OWN_VIOLATION_RECORD` (test `nobody_records_or_cancels_his_own_penalty`).
- [x] own penalty cancel refused `OWN_VIOLATION_CANCEL` on the discipline engine and the api-shaped generic
      engine, owner-as-subject too (same test); api unit test pins the guard in the generic engine.
- [x] colleague HR and owner (not the subject) cancel; own leave request still cancellable (same test).
- [ ] CI green (contract drift, clippy, DB tests, web).

## Evidence
- Local: `cargo fmt --all --check` clean; `cargo check -j 2 -p discipline --tests --all-features` → Finished, 0
  warnings (private target dir, deleted after). DB tests + web tests + contract drift: CI (no Docker /
  no full build on this machine, per orch instruction).
- PR: see daily report HANDOFF.

## Log
- 2026-12-12 created + claimed by claude-backend (orch brief, decision t131-2); built; moved to review.
- 2026-12-12 extended by orch decision (block self-record + self-cancel, decisions 6–11); merged main; back in review.
