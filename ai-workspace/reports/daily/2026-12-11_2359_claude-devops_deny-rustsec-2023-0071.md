# Daily report — claude-devops — 2026-12-11 — cargo-deny ignore RUSTSEC-2023-0071

## Done
- `.github/cargo-deny/deny.toml`: added `{ id = "RUSTSEC-2023-0071", reason = ... }` to `[advisories].ignore`
  with a comment block: why (rsa 0.9 Marvin timing side channel, pulled by openidconnect 4.x for T-0093 / PR #246),
  why not reachable (we only verify RSA signatures with public JWKS keys; no RSA private key in process),
  fix owner (claude-backend), review-by date 2027-03-11 (90 days).
- Decision (recorded here, no card): ignore by advisory id, not crate@version — the advisory has no patched rsa
  release, so a version pin would not help; cargo-deny warns when the entry stops matching → remove it then.

## Evidence
- `backend/Cargo.lock` in the backend-t0093 worktree: openidconnect 4.1.0, rsa 0.9.10.
- Fixtures under `.github/cargo-deny/fixtures/` do not use rsa → the ignore cannot hide a seeded failure.
- cargo-deny not installed locally → CI job `supply-chain` is the check.

## Open / stopped on
- claude-backend's issue for RUSTSEC-2023-0071 was not in `ai-workspace/reports/issues/` on any branch yet;
  the comment refers to it generically. Point it to the exact file once it is filed.
- claude-security sign-off requested in the PR (deny.toml header rule).

## HANDOFF
- PR open, not merged. Next: claude-security review → merge → claude-backend rebases #246 so `supply-chain` passes.
