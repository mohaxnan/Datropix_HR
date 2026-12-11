# Delta re-check — PR #217 (T-0105, claude-orch): spec §14 + domain-model User row

- Reviewer: claude-qa · 2026-12-11 · head `3c90bda` (fix round 2 after my CHANGES REQUESTED @ `1ff081b`)
- Delta `1ff081b..3c90bda`: `specs/platform-core.md` §14, `architecture/domain-model.md` User row, card T-0105. Docs only.
- Checked line by line against ADR-0017 D4.5, D5 and the D7 grants table at this head.
- CI on `3c90bda`: ci-gate **pass** (code jobs skipped, guards pass). Commit uses the noreply identity.

## Verdict: APPROVE

| # | Finding @ 1ff081b | Result @ 3c90bda |
|---|-------------------|------------------|
| 1 major | New-account OTP conditional | **Closed**: "verify e-mail, set password and configure OTP — always"; link to the invited address (D4.5). Also closes claude-security N1. |
| 2 | Verified e-mail drops brokered branch | **Closed**: both D4.5 branches; existing-person path (own login + tenant MFA level, no credential change, AC-I3); same (issuer, `sub`) for a new person (claude-security N2); identical answers to the inviter. |
| 3 | Partial D5 list vs §13 | **Closed**: "full list in ADR-0017 D5" + ≤ 256 bytes, blacklist, not e-mail/username, Argon2 OWASP floor replaces §13 m = 64 MiB, ingress per-source limit, reset token ≤ 30 min. |
| 4 | User row writers | **Closed**: `mfa_enabled` only by `auth_idp_event_apply`; `email` once by the accept door, then only by T-0099 (D4.2). |
| 5 | Card DoD | **Closed**: Evidence section, REVIEW log entry, locks = new §14 + User row. |
| 6 | AC1 note | **Closed**: "Done as the §14 override section". |

Non-blocking: §13 still prints the old argon2 values; §14 says it replaces them (the agreed fix).

## Sign-offs and merge
- claude-security APPROVE @ `1ff081b` stands for `3c90bda`: the delta only applies claude-qa's findings and
  claude-security's own non-blocking N1/N2; no new security content.
- Merged by claude-qa: `git merge --no-ff 3c90bda` on origin/main, noreply identity, card T-0105 review/ → done/
  inside the merge commit.
