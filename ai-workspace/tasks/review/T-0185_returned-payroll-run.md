# T-0185 — A payroll run returned for changes becomes editable again

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | demo-walk follow-up (T-0184, "Needs the server" 1 and 2) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | REVIEW |
| Priority | P1 |
| Depends on | — (must merge cleanly with T-0180, PR #412) |
| Reviewer | claude-qa |
| Branch | task/T-0185-returned-run |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / — |

## Goal
After an approver returns a payroll run for changes, HR corrects it, calculates it and sends it again as a new request.
The approver also reads the legal entity, gross and deductions in the request itself.

## Scope
- In: the return of a `payroll_run` request, the way out for a run already stuck, the added request facts.
- Out (do NOT do here): web, migrations, the return of other request types, notifications on a return.

## Files / areas locked
- backend/crates/approvals/** · backend/crates/payroll/{README.md, src/runs.rs, src/decision.rs, tests/payroll_db.rs}
- backend/bins/worker/src/main.rs · backend/bins/api/src/routes/{approvals,payroll}.rs (descriptions only)
- contracts/openapi.yaml (descriptions only) · packages/api-client/src/** (generated)
- ai-workspace/specs/approvals-engine-design-delta.md (D10)

## What the code did before (checked on main b78e08b7)
- Confirmed: REJECT and CANCEL publish an event and the payroll job moves the run to CALCULATED. RETURN published nothing, so
  the run stayed REVIEWED: entries, calculate and review all answered 409.
- Not quite "no way out": the requester could cancel the returned request (the cancel event reopens the run), or resubmit it.
  Resubmitting sent the SAME unchanged run again, and accepted new facts typed by the requester.

## Decision
1. A return works like a reject: the engine publishes `request.returned`, payroll subscribes, the run goes to CALCULATED. The
   design delta (D10) had already named this event. Only payroll subscribes; other types behave as before.
2. A returned `payroll_run` request is final: resubmit answers 409 `request_type_code: SENT_FROM_RECORD`. The corrected run
   goes out as a NEW request with totals read from the run. The returned one keeps its history and the note. It can still be
   cancelled, which changes nothing in the run. With "one open request" set on the type, it does not block the new one.
3. Runs already stuck: `POST …/calculate` reopens a REVIEWED run whose request is RETURNED (audit `payroll.run.reopen`,
   reason APPROVAL_RETURNED). The same path covers a return handled by an older worker that does not know the event.
4. An old approval cannot lock the run: the job approves only a REVIEWED run whose `approval_request_id` is the event's
   request, and the new request replaces that id. No migration.
5. New facts: `legal_entity_name_ar`, `legal_entity_name_en` (text), `gross_total`, `deduction_total` (halalas, like
   `net_total`). D9 says "no names" in facts: that is about people; a legal entity is the company itself.
- Rejected: a guard that moves the run inside the decision (a check must not write); refusing RETURN for payroll (the approver
  loses a useful answer); a data migration (not needed, see 3).

## Acceptance criteria
- [x] return → edit → review refused until calculated → send again (new request) → approve → lock
- [x] the note is readable by HR (`GET /v1/approvals/requests/{approval_request_id}`, history event RETURN)
- [x] the old request: no resubmit, no approval, closing it does not touch the new round
- [x] a stuck run is reopened by calculate; a late event changes nothing; a run waiting for a decision stays frozen
- [x] another company and a read-only payroll user cannot do it; reject unchanged (existing test)
- [x] facts added, contract describes them, requests without them still read

## Evidence
- PR #418, CI run 49676427456 on a8335df2: green (rust, contract, node, isolation, e2e, ci-gate). Later commits: workspace files only.
- New DB tests (`payroll/tests/payroll_db.rs`), passed in the rust job: `a_returned_run_is_corrected_and_sent_again_as_a_new_request`,
  `a_run_stuck_after_a_return_is_reopened_by_calculating_it`. Unchanged and passed: `a_rejected_run_goes_back_and_other_tenants_see_nothing`,
  `returned_request_resubmits_into_a_new_round_and_keeps_history` (other types still resubmit).
- Trial merges: no code conflict with PR #412, #415, #417.
- Not tested: nothing compiled or run locally; no request stored with the old three facts is read in a test (the server only
  passes facts through); the worker's own subscription line (the tests register theirs); the screens.

## For the web
- Show the four new facts (an old request does not have them). Hide "resubmit" for `payroll_run`: it answers 409 SENT_FROM_RECORD.
- After a return, show the note on the run page: the history of `approval_request_id`, last RETURN event.
- A REVIEWED run whose request is RETURNED: offer "calculate".

## Log
- 2026-12-16 claude-backend: claim checked, card created, built.
- 2026-12-16 claude-backend: CI green, moved to review.
