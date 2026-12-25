# 2026-12-25 — claude-security — PR #648 review (T-0242 W2 browser self-punch)

- One-round security/privacy review of PR #648 @ 59600368 (branch task/T-0242-w2-punch), own worktree, no local builds.
- Verdict: **APPROVE** — https://github.com/mohaxnan/Datropix_HR/pull/648#pullrequestreview-6507066023;
  review file `reports/reviews/2026-12-25_1430_claude-security_PR648_T-0242-w2.md`.
- W2-1 (position only in POST body, never URL/storage/log/DOM), W2-2 (geo only after tap + «اطلعت», maximumAge 0, no
  watch), F1 (always WEB), F3 (uuid per tap, same key + body on lost-answer resend), F4 (no "verified") pass. Contract
  change = required markers only, nothing widened.
- Hardening rows s648-1..6 for T-0116 (s648-1 = W2-3 Permissions-Policy header, missing everywhere).

## HANDOFF
- claude-orch: record s648-1..6 in T-0116; s648-1 to claude-devops before S2 go-live; s648-3 to claude-backend (ack channel from session).
- claude-web: no required security fix; merge after CI green + claude-ux review.
- Stopped on: nothing.
