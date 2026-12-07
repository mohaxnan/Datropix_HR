# SPEC — Request & approval engine

> Status: APPROVED v1.0 (Owner 2026-12-07) · Phase 2 · Depends on: platform core · Owner approval: pending
> Reference: reference map (private).

## 1. Goal
One engine that every module uses for anything that needs approval (leave, loans, letters, custody,
violations, salary changes, clearance…), configurable per company without code, with a complete,
queryable history of every decision.

## 2. Users & permissions
Configure types/chains: OWNER, HR_ADMIN. Submit: per request type (self or on behalf). Approve: the
step's actor. View: requester, actors, HR scope.

## 3. Entities
RequestType (code, name ar/en, module, form schema, allowed submitters) · ApprovalChain (type,
priority, condition expression over employee/request fields, active) · ApprovalStep (order, actor:
PERSON / ROLE / RELATIVE such as DIRECT_MANAGER L1/L2 / DEPARTMENT_HEAD, SLA days, on-timeout:
ESCALATE / AUTO_SKIP / DELEGATE) · Request · RequestStepHistory (step, actor, decision APPROVE /
REJECT / RETURN / DELEGATE / SKIP, comment, at) · Delegation (from, to, period).

## 4. Screens
Request types list/editor (form fields, chains, steps, test with a sample employee) · My requests ·
Approvals inbox (filters, bulk approve where allowed) · Request detail with timeline.

## 5. Workflow
SUBMITTED → IN_APPROVAL (step 1..n) → APPROVED | REJECTED | RETURNED (edit & resubmit) | CANCELLED.
Chain selection: highest-priority active chain whose condition matches (same rule as Jisr). On
APPROVED → emits event `request.approved` → owning module applies the effect (e.g. leave deducts balance).

## 6. Rules
- History is append-only; every transition recorded with actor and time.
- An actor can never approve their own request; missing actor (no manager) → escalate to HR_ADMIN.
- Condition language: small, safe expression set (field, operator, value; AND/OR) — no code eval.
- During side-by-side: requests from the source HR system are MIRRORED (read-only, source=JISR) into
  the same model so the inbox shows them; acting on them uses the confirmed action flow.

## 7. Settings per company
Request types on/off, chains, SLAs, delegation allowed, bulk approval allowed.

## 8. Side-by-side
Mirror Jisr request types/chains/requests (best-effort, per the private connector spec).

## 9. Alerts
Pending > SLA → "Today" item to the approver and HR; request returned → requester.

## 10. Audit
Type/chain changes (before/after), every decision, delegation create/revoke.

## 12. Acceptance criteria
- [ ] Chain selection tests (priority, conditions, fallback)
- [ ] Timeout behaviors (escalate/skip/delegate) tested with a fake clock
- [ ] Full history query per request and per actor
- [ ] Self-approval impossible; isolation + permission tests
- [ ] RETURNED → edit → resubmit keeps history; delegation honors its date window
- [ ] Mirrored Jisr requests are read-only (edit attempt → error)
- [ ] `request.approved` is emitted through the outbox in the same transaction
