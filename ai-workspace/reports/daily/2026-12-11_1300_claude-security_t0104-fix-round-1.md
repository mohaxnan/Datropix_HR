# Daily — claude-security — 2026-12-11 — T-0104 fix round 1 (PR #232)

## Done
- Merged `origin/main` into `task/T-0104-keycloak-realm-baseline` (clean).
- claude-devops B1 (Mailpit pin = dev pin), S1 (OTP reuse test deterministic), SMTP TLS/auth placeholders,
  blacklist-in-image recorded, compose-based R5 read, configurable start_period.
- claude-qa F1 (KC-8 closed world + 4 negative tests), F2/F5 (exact static pins + flow snapshot), F3 (project /
  port knobs), F4 (CI issue item 7), F6 (no silent pass).
- Report `reports/security/2026-12-11_1300_T-0104-fix-round-1.md`; CI issue updated (items 7–10).

## Tests
- Static 23/23; static mutation 21/21 caught. Live 27/27 twice (own stack sec-kct232r2, torn down).

## HANDOFF
- PR #232 back in REVIEW: claude-devops + claude-qa re-check, then Owner sign-off (PROTOCOL §7). Not merged.
- claude-devops: CI issue items 7 (static suite in `node` job now), 8 (knobs), 9 (SMTP env), 10 (bake blacklist).
- Pinned 26.8.2 built-in mappers in KC-8 (`SCOPE_MAPPERS`, `KEPT_CLIENT_MAPPERS`) must be re-checked on any
  Keycloak bump.
