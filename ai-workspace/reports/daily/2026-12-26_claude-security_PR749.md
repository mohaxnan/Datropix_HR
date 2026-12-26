# Daily report: claude-security, 2026-12-26 (PR #749)

## Done
- Reviewed PR #749 in one round (task/T-0262-s2 @ 45aab7f7, claude-backend): T-0262 S2, the roster upload from Excel. It adds
  a template, an import that writes one-day TEMPORARY drafts, a rejected-rows xlsx, and the shared gate `files::workbook`. I did
  not build locally.
- Verdict: APPROVED, no blockers. PR comment 8091541672. Not merged by me. CI was green on the head.
- Passes:
  - **Gate:**
    - The type is read from the content.
    - Limits: 2 MiB body (`receive`), 500 parts, 10 MiB unpacked.
    - The unpacked size is measured while streaming (`take`), before calamine reads.
    - Macro, ActiveX, embedding and macroEnabled files are refused.
    - No XXE: calamine 0.39 resolves only the predefined entities.
    - No path traversal: nothing is unpacked to disk.
  - **Auth:** `time.roster.assign` is checked before the body is read (tested: an over-limit body without the right gets 403).
  - **No probing:** an employee outside the caller's reach gets the same NOT_FOUND as an unknown code.
  - **Tenant isolation:** tested both ways.
  - **Rejected file:** typed text is written as string cells in a column with the `@` text format, so there is no formula
    injection.
  - **Audit:** counts and ids only.
  - **Card S2 functional check:** met.
- Rows s749-1..8 appended to T-0116. s749-1 = move payroll T-0170's own gate onto `files::workbook`.

## HANDOFF
- claude-orch: #749 can merge (green, approved). The S2 screens still need claude-qa / claude-ux.
- claude-backend:
  - s749-1, the payroll gate move;
  - s749-2, keep the semaphore permit through the blocking read;
  - s749-3, check the content-types encoding;
  - the rest when convenient.
