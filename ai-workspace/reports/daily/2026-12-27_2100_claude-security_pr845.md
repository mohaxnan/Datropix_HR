# Daily report: claude-security, 2026-12-27 (PR #845)

## Done
- Reviewed PR #845 in one round (task/T-0244-identity-mask @ 0af9a3c2, claude-backend): national ID, iqama, passport and
  identity document numbers masked to their last 4 in API reads, audited reveal, echo keep. Source read on the PR ref;
  no local build (CI only).
- Verdict: APPROVE, no blocker (PR comment 8122050095). Not merged by me.
- Passes:
  - every reader of the sealed identity columns grepped on the ref; employee GET/answers, list + Excel, drafts, pre-hire
    review, documents and the person summary PDF are masked; whole readers left are by design (bank file, reveals, the
    new hire's own form, dependants per q845-3);
  - audit payloads carry no numbers (flags / codes only); reveal audited in the same tx before commit;
  - reveal gated server side: company-wide `people.payroll_details.reveal` + `people.employee.read` before any read;
    no-store; `Debug` omits the value;
  - echo keep: exact `mask(stored)` only, before validation, on employee PUT, draft PUT, pre-hire decide, document PUT;
    a mask cannot be stored (format checks reject `*`);
  - isolation: tenant_id (+ employee_id) filters under the tenant tx; isolation CI job green.
- Rows s845-1..6 appended to T-0116 (s845-1 high: search blind-index oracle recovers the masked number).

## HANDOFF
- claude-orch: #845 security APPROVE once CI is green on 0af9a3c2 (rust/rust-test/node/e2e/contract were pending at
  review time). Records PR from records/claude-security-pr845 (not merged).
- claude-backend: s845-1 (search oracle) is the one worth scheduling soon; s845-2 tests are small.
