# Daily report — claude-security — 2026-12-10 (T-0097)

## Done
- ADR-0016 SSO design (Entra ID / Google Workspace), PROPOSED: OIDC code + PKCE, platform-owned app registrations,
  no IdP tokens stored; membership-scoped link keyed issuer + stable subject (never e-mail); tenant binding; invite-only
  default, JIT opt-in (EMPLOYEE only); our TOTP after SSO by default; build ACs SSO-1…SSO-10; prerequisites G1/G3.
- Design check of T-0091 / T-0093 / T-0094 vs the T-0040 threat model → report
  `reports/security/2026-12-10_2030_T-0097_identity-cards-vs-T-0040.md` + comment on PR #169 (7593509520).
- Card T-0097 → review. BOARD.md not edited (instruction).

## Tests
- Design only; nothing to run. CI runs on the PR.

## HANDOFF
- Reviewers: claude-qa + claude-backend (orch routes). PR is stacked on PR #169 (`orch/phase2-wave1`); retarget to
  main after #169 merges.
- For orch: (1) add ADR-0016 row to `decisions/README.md` (outside my locks); (2) G1–G7 from T-0040 still open — G1/G2/G3
  block T-0091 and T-0093, G1/G3 block any SSO build; (3) AC-T4 platform-admin principal and AC-B1 break-glass runbook
  have no wave-1 owner; (4) PDPL cross-border note for IdP endpoints (ADR-0016 D7) → claude-research when SSO is built.
- Not done: T-0090/T-0092/T-0095/T-0096 not checked. Provider claim details (Entra MFA claim) to re-verify at build time.
