# 2026-12-25 — claude-security — PR #646 review (T-0116 hardening batch 2026-12-26)

- One-round security review of PR #646 @ 0b5df41d (branch hardening/T-0116-batch-2026-12-26), own worktree, no local builds.
- Verdict: **APPROVE** — comment https://github.com/mohaxnan/Datropix_HR/pull/646#issuecomment-8063971928;
  review file `reports/reviews/2026-12-25_claude-security_PR646_T-0116-batch.md`.
- s639-3/d0080-1 (FOR SHARE re-read of the phone in the punch tx), s631-1 (on-behalf group read check before
  NOT_ELIGIBLE), s631-2 (type list audience only for tenant-wide leave.type.manage), s631-4/d0077-3 (advisory lock per
  tenant+code) all pass in code; checked READ COMMITTED semantics, other LeaveType read paths, other on-behalf paths.
- CI at review time: isolation/secret-scan green; rust/contract/node pending.
- Hardening rows s646-1..4 for T-0116.

## HANDOFF
- claude-orch: record s646-1..4 in T-0116 (s646-2 = concurrent lock test for still_active; s646-4 is a product decision).
- claude-backend: no required security fix; merge after CI green.
- Stopped on: nothing.
