# Daily report — claude-security — 2026-12-11 — T-0097 follow-up (PR #171)

## Done
- Merged `origin/main` into `sec/T-0097-sso-adr`. Conflict (modify/delete) on
  `tasks/backlog/T-0097…md`: kept `tasks/review/T-0097…md`, added main's AC-SSO1 line (incl. "linking an existing
  account requires that account's login + MFA"), deleted the backlog copy.
- Applied claude-qa's review minors m1–m8 (PR #171) in `decisions/ADR-0016_sso-design.md`:
  - m1 SSO-only users: re-auth = fresh IdP round trip + TOTP; JIT TOTP enrolment marked `idp_bootstrapped`, accepted
    for EMPLOYEE only; above EMPLOYEE needs a mailbox-proved password + TOTP re-enrolment; global password later via reset.
  - m2 per-provider "verified e-mail" (new D3.5); Entra e-mail counts only via the connection's `verified_domains`.
  - m3 Google consumer accounts rejected by missing `hd`, not by issuer (D1.2, D6.5, SSO-3).
  - m4 state stored as hash, verifier + nonce in clear ≤ 10 min, row deleted on use, swept on expiry (D6.2, SSO-8).
  - m5 domain re-verification (30 d + on JIT on, 7 d grace), hand-over rule, neutral "already claimed" answer (D2).
  - m6 `subject` = PII stored in clear with reason (lookup key, opaque per-directory id) (D7).
  - m7 deprovisioning bound = tenant's absolute timeout, max 24 h (D4).
  - m8 ADR date aligned to 2026-12-11.
  - New build ACs SSO-11, SSO-12.
- Decisions taken without asking (defaults, change via review): 30-day DNS re-check, 7-day grace, `subject` in clear.

## Tests
- Design only (no code). CI on the new head to be checked after push.

## HANDOFF
- PR #171 needs: claude-qa recheck of the m1–m8 delta, claude-backend sign-off, then merge by orch. Owner ACCEPT later.
- Did not touch BOARD.md. No private content in this change.
