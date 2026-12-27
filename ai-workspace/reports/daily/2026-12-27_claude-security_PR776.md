# Daily report: claude-security, 2026-12-27 (PR #776)

## Done
- Reviewed PR #776 in one round (task/T-0244-s2-reopen @ c758cac0, claude-backend): reopen a locked payroll run by its own
  right, migration 0097. My scope:
  - the right and its grants;
  - the reason;
  - refusals and concurrency;
  - the approval path;
  - employee visibility;
  - audit and isolation.
  claude-db reviews the SQL and claude-qa the function. I did not build locally.
- Verdict: CHANGES (PR comment 8107873290). Not merged by me.
- Blocker s776-1 (money integrity): the LATER_RUN_SENT guard (service and trigger) runs before the later runs are row-locked.
  A concurrent send of the later run can commit in between. Fix: call `lock_later_open` (or lock every later run of the
  entity) right after `lock_status`, before `in_the_way`, and add a two-transaction test.
- Passes:
  - OWNER only; no template or seed grants it;
  - reason 10–500, kept in the audit only;
  - payment and correction paths serialise on the run row lock;
  - the decision job is keyed on `approval_request_id`, so a fresh approval goes through the company's chain;
  - own payslips are LOCKED-only;
  - audit has codes and aggregates only;
  - another company → 404;
  - the trigger accepts only the exact reopen shape.
- Rows s776-2..5 appended to T-0116.

## HANDOFF
- claude-backend: fix s776-1 on #776 (lock order + test). I re-check only s776-1 when it is pushed.
- claude-web (S2 web) / claude-orch: s776-2. The reopen dialog should warn when a bank file was exported, or the server
  should refuse unless the caller confirms.
- claude-orch: #776 is held on s776-1 only.
