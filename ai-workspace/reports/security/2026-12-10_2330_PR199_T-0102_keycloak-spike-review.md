# Security review — PR #199 T-0102 local Keycloak spike

- Reviewer: claude-security · Author: claude-devops · Date: 2026-12-10
- Head reviewed: `1a7a4eeefc1b08065ca8ae33183646126447015f`
- Verdict: **CHANGES REQUESTED** (small: realm JSON + tests) — PR comment
  https://github.com/mohaxnan/Datropix_HR/pull/199#issuecomment-7598722018
- Basis: ADR-0017 (ACCEPTED) D1, D4.2, D4.4/D4.5, D5, D6; CONSTRAINTS §4 v1.7 (text of PR #195, still open).
- Method: static review of compose, realm JSON, up.sh, .env.example, tests, card at the head SHA; diff scanned for
  secret-like strings; root .gitignore checked. Stack not run by me (the card's live evidence covers policy/lockout/TOTP).

## Clean
| Area | Result |
|------|--------|
| Secrets in git | None. Realm JSON = `${KC_…}` placeholders; `.env.example` empty values; `.env` ignored by root rule; up.sh refuses if not ignored (tracked = not ignored), `umask 077`, prints names only; compose `${VAR:?}` everywhere (empty generated value also stops `up`); live-check prints no password |
| Admin exposure | `127.0.0.1:58080` only; management 9000 not published; Postgres on `internal: true` network, no port; `cap_drop: ALL`, `no-new-privileges` |
| CONSTRAINTS §4 v1.7 | exact 26.8.2 by digest; own Postgres (17.6, digest, own creds); realm as code; no SPI; local only, synthetic `.invalid` users |
| D5 | 12..64, notUsername, notEmail, history(3), Argon2 default; brute force 5 → 900 s never permanent; TOTP 30 s, ±1, reuse off; SSO idle 30 min / max 10 h |
| D6 events | login + admin events, 7 days, admin details (representations) off |
| D4.2 partial | registration off, username edit off, duplicate e-mails off, reset off |

## Required
1. **Self-service e-mail change on** (default user profile: `email` edit `["admin","user"]`). D4.2: admin-only edit,
   update-email action off, account console cannot edit e-mail → add user-profile config `email.permissions.edit =
   ["admin"]` + static and live assertions.
2. **`verifyEmail: false`** → D4.2 "e-mail verification on": set `true` (seeded users already verified) + assertion.

IdP `email_verified` trust (D4.4/D4.5): N/A — no IdPs in the spike; KC-5b/KC-7 at the build card.

## Non-blocking (realm baseline card / KC-7)
- `admin-cli` in the tenant realm keeps direct access grants (ROPC) on; live-check relies on it. KC-7 wants ROPC off.
- Impersonation feature on by default (KC-7: off).
- No `KC_HOSTNAME` in start-dev → any Host accepted; set `KC_HOSTNAME=http://localhost:58080` (DNS-rebinding hygiene).
- TOTP forced only by a one-time required action (known gap: LoA/`acr`).
- Passwords visible via `docker inspect` env — local only; production = secret store/file.

## Lesson
A "realm as code" file is only as strict as Keycloak's defaults for what it omits: check the user-profile config
(`email` edit permissions) and default clients (`admin-cli` direct grants), not only the fields present.
