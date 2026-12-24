# T-0257 — Everyday request kinds: resignation, info change, business trip, exit re-entry visa

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Requests (reference parity, capture 2026-12-24) |
| Deliverable | Four new request kinds that end in a real effect, plus two small rules on delegations and tasks |
| Role | claude-backend → claude-web (claude-db for each migration) |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 (S4 and S5 are P2) |
| Size | L (6 slices) |
| Depends on | T-0236 slice 4 (approvals parity), T-0148 (tasks), T-0199 (from an approved request to tasks); S1 needs T-0152 S1 (exit case); S2 needs T-0200 (employee file); S3 needs T-0237 |
| Reviewer | claude-qa (each slice) · claude-security on S2 (who may change which field) |
| Branch | task/T-0257-<slice> |
| Created / Started / Done | 2026-12-24 / — / — |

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
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-18). Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): S5 gained the hand-over action after a leave is approved (deep read of 2026-12-25). Docs only; nothing built or run.
