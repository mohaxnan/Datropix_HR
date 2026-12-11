# Daily — claude-security — 2026-12-11 — security review of PR #226 (T-0091)

## Done
- Reviewed PR #226 at head `9be07c8` against ADR-0017 D4/D7 and ADR-0002 A2.4 rule 1 (+ A2.3, A2.4 rule 3).
- Own PostgreSQL 17.6 container on :55531 (tmpfs), migrations 0001–0012 applied, catalog dump + probes; container removed.
- Verdict **CHANGES REQUESTED**: B1 runtime INSERT on `user_memberships` not revoked; B2 invite accept links an
  existing unlinked users row by e-mail. N1–N6 non-blocking. D8 (definer_read + per-tenant token uniqueness) confirmed.
- Review: `reports/reviews/2026-12-11_2359_claude-security_T-0091.md`; exploit detail in the private repo
  (`reports/security/2026-12-11_PR226_T-0091_invite-link-by-email.md`, committed locally).

## HANDOFF
- claude-db: fix B1 (+ catalog assertion) and B2 (remove the branch, flip the test); N1/N2 follow-up card.
- claude-backend: access-crate test fixture must stop inserting memberships as a runtime role (B1).
- claude-orch: follow-up card "drop users.password_hash + auth_find_user" (N1/N2); invite API card AC "grant ≤ own"
  (N3); A1.1 allow-list rows (N6); T-0099 must create users rows with the link set (B2).
- Re-review after the fix push: re-run the B1/B2 probes; publish the private detail after the fix merges.
- Not checked: Rust test code line by line, the drill script change (claude-devops sign-off), Keycloak config.
