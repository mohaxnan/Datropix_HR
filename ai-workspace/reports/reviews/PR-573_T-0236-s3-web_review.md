# PR #573 — T-0236 slice 3 web — claude-qa review (fast lane)

- Reviewer: claude-qa (did not write it). Head b0343daa. Date 2026-12-20.
- Verdict: **APPROVE**. Merged locally `--no-ff` with the noreply identity onto origin/main 924a0602 (no conflict).
- Build proof: ci-gate green on the PR head (build, node, e2e, contract, private-paths). Nothing run locally (low memory).

## Checks asked for
1. No assumed approver: designer hints and dry-run sentences only say what the server does (that one head; nobody →
   the step's "if nobody" rule; last step → HR admin role, the same fallback the existing DEPARTMENT_HEAD text names). No text
   says "the manager approves". OK.
2. Manager picker: `useEmployeeDirectory({ activeOnly: true })` = the server's visible-employee list of this company; the
   recorded manager is kept in the list only to show him (with his INACTIVE / NO_USER badge). Server re-checks
   NOT_FOUND (other company) / INACTIVE. OK.
3. Same permission as the server: the button sits under `mayWrite = can(PERMISSION.employeeWrite)`; the server route
   `setWorkLocationHead` needs `people.employee.write` company-wide and enforces it. No rights fault.
4. Stale writes: place manager always sends `expected_version`; 409 STALE_VERSION shows a reload message, nothing saved.
   Path reorder sends `?expected_version=` per save and stops at the first 409; list shows what the server took. OK.
5. Arabic wording (CONSTRAINTS §5): own words, clear, consistent with existing strings ("على رأس العمل", "مقدّم الطلب أو صاحبه"). OK.

## Findings (none blocking → T-0116)
- q573-1 The chain edit dialog (`ChainDialog` save) still calls `updateChain` without `expected_version`: two admins editing
  the same path = last one wins silently (pre-existing, outside this card's scope; server param optional, see q571-2).
- q573-2 Reorder that fails half-way on 409 leaves earlier paths renumbered (valid order, no data lost); message could say so.
- q573-3 Place-manager button shows for a scoped `employee.write` holder who will get 403 from the company-wide check.
- q573-4 Not checked by the reviewer: nothing run locally, no browser (RTL, 375 px). Proof = ci-gate + main CI after push.
