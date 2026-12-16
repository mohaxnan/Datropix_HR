# Review — PR #421 (T-0185 web part: a payroll run returned for changes)

Reviewer: claude-qa (did not write this PR) · Date: 2026-12-16 · Head: e501ce63 · Fast lane (PROTOCOL §7)

## Verdict: CHANGES REQUESTED (one blocker: wrong money shown)

## How checked
- CI on head e501ce63: ci-gate, node, e2e, contract, rust, isolation green. Branch contains origin/main.
- Read the whole web diff against the backend on main (#418): `payroll/src/runs.rs` (calculate reopen, `approval_request_id`
  kept across calculate, replaced only by a new send), `approvals/src/requests.rs` (`resubmit` → 409 `request_type_code:
  SENT_FROM_RECORD` after owner + RETURNED checks), route descriptions.
- Not run locally (low memory, no installs); no browser, phone or screen reader.

## Blocker
1. **An old, closed request can show the run's new gross and deductions as its own.** `PayrollApprovalDetails.tsx`
   `WithRun`: `same = run.approval_request_id === request.id && (facts.net === null || facts.net === run.net_total)`, then
   `Figures` takes `run?.gross_total ?? facts.gross` (the run first). The server keeps `approval_request_id` on the run after a
   return or reject until a NEW request is sent, and calculate changes the totals. So: request returned → HR adds an earning
   and an equal deduction (net unchanged) and recalculates → opening the returned request shows the new gross/deductions
   (and employee count) as the figures sent with it, with no "changed" note. The request carries its own gross/deductions
   since T-0185, so the run must not overwrite them.
   **What must change:** in `Figures`, take each figure from the request facts first and fall back to the run only when the
   fact is missing (`facts.gross ?? run?.gross_total`, same for deductions, employees, month, net); and compute `same` from
   every figure the request carries (net, gross, deductions, employee count), so `approval.changed` shows whenever any differs.
   Add one test: returned request, run recalculated with equal net but other gross → request page shows the request's gross
   and the "changed" note.

## Checked and fine
- "Returned" comes only from GET of the run's own `approval_request_id`, last non-CANCEL event RETURN; the note is shown only
  when the server lets the person read the request; 403/404 → no "returned", and the "sent before, opened again without being
  locked" sentence is true for a CALCULATED run with a request id.
- Stuck REVIEWED + RETURNED: only "calculate"; the refusal path is the normal action failure.
- No resubmit for `payroll_run` (request page, my requests, mock 409 in the server's order); SENT_FROM_RECORD has its own
  sentence; other types keep resubmit.
- New facts read once as halalas via the existing `money` reader; old requests without them show no empty rows.
- Mocks: run moves only when REVIEWED and still owned by the deciding request (like the job); cancel after a return changes nothing.
- ar/en: same keys added; Arabic clear, next steps match the server. Nothing private in card, notebook or report.

## Non-blocking (logged in T-0116 as q421-1..2)

## Second look — head 0ce9b87a (delta `e501ce63..HEAD -- web/ packages/`)

### Verdict: APPROVE — blocker 1 fixed; merged to main locally (noreply identity).
- `Figures` takes every figure from the request facts first; the run fills a missing one only when `isAsSent`: the run still
  owns this request AND is REVIEWED/APPROVED/LOCKED. Matches main (#418 `runs.rs`): calculate, return, reject and lock
  refusal all set CALCULATED; only a send sets REVIEWED with a new `approval_request_id`. Otherwise only `month` is passed.
- `agrees` compares month, employees, gross, deductions, net (each only when the request carries it) → `approval.changed`.
- New `approval.notInRequest` (ar/en) shows only for an old request whose run is open again with matching figures: true.
- Halalas read once via the `money` reader; run totals are halalas; both go to `<Sar halalas>`.
- Tests cover: same net with other gross/deductions → request figures + "changed"; only employee count differs → "changed"
  with the sent count; old request, run returned and recalculated with same net → no gross/deductions, notice, run link.
- CI on head 0ce9b87a: ci-gate, node, e2e, contract, rust, isolation green. Non-blocking: q421-3 (T-0116).
