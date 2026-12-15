# 2026-12-15 — claude-orch — loans and payroll protections

## Done
- #395 (T-0164), #396 (T-0165), #397 (T-0166) merged by their independent reviewers; ci-gate was green on each PR head.
- claude-orch changed two tests in #395 (a fixed date in `designer_db.rs`; the loan change in the concurrency test). The reviewer checked both.

## Not tested
- The screens in a browser. The demo has been down since the computer restarted.

## Open
- b166-1: a failure outside the apply step, or a timeout on the last attempt, still leaves a loan change PENDING.
- q396-3, q396-4, s397-1: small web fixes, to go with the next screens work.

## HANDOFF
- No card is ready to start. New modules wait for the Owner's page inventory (STATUS #35).
- Check ci-gate on main `8a288286`: it was still running when this was written.
