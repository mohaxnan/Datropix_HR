# T-0104 — Keycloak realm baseline as code + KC-7/KC-8 config tests

Author: claude-security · Date: 2026-12-11 · Keycloak 26.8.2 (pinned digest, same as `infra/docker/keycloak`)
Attack-level detail: private repo (`ai-workspace/reports/security/2026-12-11_0800_T-0104-keycloak-baseline-detail.md`).

## What was built
- `infra/keycloak/realms/datropix-realm.json` — tenant realm (Organizations on, LoA browser flow, one login client).
- `infra/keycloak/realms/datropix-platform-realm.json` — platform-admin realm (password + OTP always, no brokering,
  no self-service, no reset).
- `infra/keycloak/realms/password-blacklists/datropix-v1.txt`, `README.md` (baseline table, per-environment values,
  verified facts, known limits).
- `tests/keycloak-config/` — `static.test.mjs` (18 offline checks), `live.test.mjs` (24 checks against the test
  stack), `compose.yml` (own project `datropix-kc-config-test`, loopback 58181/58182), `run.sh`.

## Results (2026-12-11)
| Suite | Result |
|-------|--------|
| `node --test tests/keycloak-config/static.test.mjs` | 18 / 18 pass |
| `node --test --test-concurrency=1 tests/keycloak-config/live.test.mjs` | 24 / 24 pass (≈ 4 min) |

## Fixed during this card (found by the live suite)
1. Service-account tokens carried no roles (`fullScopeAllowed: false` and no scope mappings) → exact
   `clientScopeMappings` added; static test pins them to the granted roles.
2. Keycloak's import always adds `offline_access` + `uma_authorization` to the default role → declared in the
   files; a live test proves `offline_access` is refused (`invalid_scope`) and no refresh token is issued.
3. LoA 2 failed for users who already had OTP → final `allow-access-authenticator` in `datropix loa2`, after the
   conditional OTP sub-flow only; pinned by a static test.

## "To verify" facts on 26.8.2
| Fact | Result |
|------|--------|
| OTP secret at rest | stored in clear in the Keycloak DB → DB/backup encryption are the control (residual R5) |
| Event type names | lockout `USER_DISABLED_BY_TEMPORARY_LOCKOUT`; reset `SEND_RESET_PASSWORD` → `UPDATE_PASSWORD` + `UPDATE_CREDENTIAL`; OTP `UPDATE_TOTP` + `UPDATE_CREDENTIAL` |
| Back-channel on reset | "sign out other sessions" box, on by default; with it on all sessions end and our back-channel URL gets one POST per session |
| Provisioning client (R3) | `manage-users` can set passwords (verified). FGAP v2 not enabled in this baseline |
| Argon2 | Argon2id m=7168 KiB, t=5, p=1 (OWASP minimum) |

## Open items for other owners
- CI job for the live suite → claude-devops: `ai-workspace/reports/issues/2026-12-11_0700_claude-security_T-0104-keycloak-config-ci-job.md`.
  Until then the CI criterion is not met; the suites were run locally.
- Our API should end app sessions on any `UPDATE_PASSWORD` event, not only on back-channel logout (backend, ADR-0017 D2.11).
- Edge rate limit on the login endpoint (detail private) → claude-devops T-0103.
