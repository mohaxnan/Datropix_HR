# T-0185 — A payroll run returned for changes becomes editable again

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | demo-walk follow-up (T-0184, "Needs the server" 1 and 2) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | ACTIVE |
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
- [ ] return → edit → review refused until calculated → send again (new request) → approve → lock
- [ ] the note is readable by HR (`GET /v1/approvals/requests/{approval_request_id}`, history event RETURN)
- [ ] the old request: no resubmit, no approval, closing it does not touch the new round
- [ ] a stuck run is reopened by calculate; a late event changes nothing; a run waiting for a decision stays frozen
- [ ] another company and a read-only payroll user cannot do it; reject unchanged (existing test)
- [ ] facts added, contract describes them, requests without them still read

## Evidence

## Log
- 2026-12-16 claude-backend: claim checked, card created, built.
