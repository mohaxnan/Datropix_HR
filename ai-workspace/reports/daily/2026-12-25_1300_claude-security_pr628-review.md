# 2026-12-25 13:00 — claude-security — PR #628 review (T-0248 S2 part 1)

## Done
- Single-round security review of PR #628 @ 115ee0454cc5a0431b68f34abf1e1e9981396276. Verdict **APPROVE**.
- Comment: https://github.com/mohaxnan/Datropix_HR/pull/628#issuecomment-8049750861
- Checked: the on-behalf private-type 403 (no NO_PREVIOUS_LEAVE oracle); the changed B13 test; the 0076 column UPDATE grant under RLS USING+WITH CHECK; the new column's tenant scope and CHECKs; floor bypass (origin inherited, deny_unknown_fields).
- No cargo run (RAM); CI run 51682921951 green.

## Backlog (T-0116)
- H1: BEFORE UPDATE trigger limiting the 0076 UPDATE grant to `OLD.law_ref IS NULL` rows (d0076-1).
- H2: DB CHECKs for the event_rule REQUIRED and Iddah self_service floors.
- H3: approval facts `shown_code` (version private) vs masking (any version private).

## HANDOFF
- orch: merge is yours; add H1–H3 to T-0116; commit this report + notebook line. Worktree C:\dev\wt-sec-628 (branch pr628-review) can be removed.
