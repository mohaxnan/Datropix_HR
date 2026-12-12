# T-0139 — One OTP prompt per sign-in (UAT finding L3)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (UAT fixes) |
| Deliverable | UAT finding L3 (`ai-workspace/uat/06_live-run-findings.md`, PR #361) |
| Role | claude-devops |
| Owner | claude-devops |
| Status | REVIEW |
| Priority | P0 (BLOCKER for UAT) |
| Depends on | ADR-0017 (ACCEPTED), T-0104 realm baseline (merged) |
| Reviewer | claude-security (auth change; fast lane PROTOCOL §7) |
| Branch | task/T-0139-one-otp-prompt |
| Created / Started / Done | 2026-12-12 / 2026-12-12 / — |

## Goal
A user with TOTP in a company that requires MFA is asked for the OTP exactly once per sign-in, with no weakening of
any MFA rule, code-reuse or lockout setting.

## Cause (confirmed in Keycloak 26.8.2 source and in our code)
- The API asked `acr_values=loa1` at sign-in. Inside `datropix loa1`, the conditional sub-flow `datropix user otp`
  asks the OTP, but a level is only recorded by a `Condition - Level of Authentication` whose sub-flow succeeds
  (`ConditionalLoaAuthenticator.onParentFlowSuccess`, `DefaultAuthenticationFlow.checkAuthCallback`), so the login
  ended at level 1 and the token said `loa1` (the token's `acr` is also capped by the requested value:
  `AcrProtocolMapper.getAcr` → `mapLoaToAcr(loa, map, requested)`).
- `login.rs` saw `loa1 < loa2` for an MFA company and started a step-up. That second request is a NEW authentication:
  level 1 came from the SSO session, `datropix user otp` did not run in it, so `datropix loa2 otp` (condition "user
  otp NOT executed") asked again. Same code refused (`otpPolicyCodeReusable=false`), retries → lockout.

## Fix (Keycloak's own LoA mechanism + 2 strings in the API)
Realm `datropix` (`infra/keycloak/realms/datropix-realm.json`):
- `acr.loa.map` = `{"loa1":1,"loa2":2,"loa2-required":3}`.
- `datropix loa1` and `datropix user otp`: **unchanged** (password, then OTP or recovery code for every user who has one).
- `datropix loa2` (level 2, NEW content): `Condition - Level of Authentication` (level 2, **max age 0**) AND
  `Condition - sub-flow executed` (`datropix user otp`, `executed`) → `Allow access`. No factor of its own, no
  enrolment. Keycloak marks a conditional sub-flow SUCCESS only when one of its factors (OTP / recovery code) was
  accepted, so level 2 = "password + the user's own second factor in this authentication".
- `datropix loa2 required` (level 3 = the old `datropix loa2`, renamed): level condition (3, max age 36000) →
  conditional `datropix loa2 otp` (OTP form REQUIRED unless `datropix user otp` ran in this authentication; a user
  without OTP must enrol) → `Allow access`.
API (`backend/crates/identity/src/id_token.rs`): `Loa::requested_acr()` asks `loa2` for a company without MFA and
`loa2-required` for one with MFA (step-up, re-auth); `loa2` and `loa2-required` both parse as `PasswordAndOtp`. No
other logic changed: the API still refuses a session that needs MFA unless the checked `acr` is an MFA value.

Why three levels (no smaller realm-only fix exists): `ConditionalLoaAuthenticator.matchCondition` refuses any level
above the requested one, and `getLowestLoaForAcrValues` takes the LOWEST of several requested values. For a user with
OTP to reach a higher level than a password-only user in the same request, that level must be ≤ the requested one
and must not enrol; enrolment for MFA companies must then live in a level above it. Alternatives rejected: trusting
the `amr` claim (our own logic, acr stays `loa1`), moving OTP out of level 1 (an `acr=loa1` request would then let an
OTP user in with the password alone), forcing OTP for everyone (policy change for non-MFA companies).

## Why each requirement holds (Keycloak 26.8.2 code paths)
1. **User with TOTP, MFA company, sign-in** (`prompt=login`, `max_age=0`, `acr_values=loa2`): level 1 → password,
   then `datropix user otp` → ONE OTP prompt → level 1. Level 2: requested 2 ≥ 2, not reused (forced re-auth), user
   otp EXECUTED → allow → level 2. Level 3 not requested → skipped. Token `acr=loa2` → MFA → session, no step-up.
2. **MFA company never gets a session without a verified second factor:** unchanged API rule `claims.acr < needed →
   step-up / refusal`; the only MFA values are `loa2` (requires the user-otp sub-flow to have SUCCEEDED in this
   request) and `loa2-required` (requires either that, or the REQUIRED OTP form, before allow-access). Allow-access
   is the last step of both (and, since fix round 1, the closing step of `datropix browser forms`, which sets no
   level) and nowhere else (static test).
3. **Token says loa2 only when a second factor was verified in this authentication:** level 2 has max age 0 →
   `onParentFlowSuccess` writes it only to the current request, never to the SSO session's level map, so it is never
   reused (`isLevelAuthenticatedInPreviousAuth` finds nothing). A password-only user asking `loa2` stays at level 1
   (the user-otp sub-flow is SKIPPED → condition false → level-2 sub-flow skipped) and the token says `loa1`
   (`mapLoaToAcr` falls back to the highest mapped value ≤ reached level). The one reuse left is the pre-existing
   step-up behaviour (old `loa2`, now level 3, max age 10 h): a round trip WITHOUT `prompt=login` from a browser that
   already has a live session of ours may carry level 3 from the same Keycloak SSO session, only if Keycloak itself
   verified the second factor there; `auth_time` then still names that authentication. Every sign-in without a
   session of ours and every re-auth is forced (`prompt=login`, `max_age=0` → `isForcedReauthentication` → no reuse).
4. **User with TOTP never let in with the password alone:** `datropix loa1` still holds the conditional OTP for every
   user who has OTP, whatever level is requested (even `loa1`, which our API no longer asks). Unchanged.
5. **Recovery codes still work:** `datropix user otp` keeps OTP | recovery code as ALTERNATIVEs; a recovery code makes
   that sub-flow SUCCESS → level 2, same as OTP.
6. **First enrolment still works:** a user without OTP in an MFA company: sign-in → `loa1` → API step-up
   `loa2-required` → level 3 → `datropix loa2 otp` (user otp NOT executed) → OTP form REQUIRED → CONFIGURE_TOTP (+
   recovery codes) → token `loa2-required`. Admin-set CONFIGURE_TOTP required action: unchanged.
7. **Re-auth (`prompt=login`, `max_age=0`) asks fresh factors:** MFA company asks `loa2-required`: no level reused
   (forced re-auth) → password + OTP (once: level 3 sees user otp executed) → `loa2-required`; a user without OTP
   must enrol. Non-MFA company asks `loa2`: password (+ OTP if the user has one). API `auth_time ≤ 5 min` unchanged.
8. **Member of an MFA and a non-MFA company:** with OTP → one prompt, `loa2`, either company opens. Without OTP →
   `loa1`, `choose_tenant` picks the non-MFA company (or the MFA one if asked, via step-up + enrolment); a later
   switch into the MFA company from a `loa1` session steps up to `loa2-required` (enrolment / OTP), never silent:
   level 2 is not reusable and level 3 was never reached in that SSO session.
9. **No change** to `otpPolicyCodeReusable` (false), OTP policy, brute force / lockout, required actions, clients,
   reset or broker flows (static test pins all of them exactly).

Mixed versions (deploy order): new API + old realm → `loa2-required` is unmapped → Keycloak treats it as level 0 and
answers `loa1` → API refuses (fails closed). Old API + new realm → `loa1`/`loa2` asks: no weakening (`loa2` still
needs a factor), but no enrolment for MFA users until the API is updated. Deploy together (README migration note).

## Scope
- In: tenant realm flow + LoA map, its static/live tests, `id_token.rs` requested/parsed acr values and their tests,
  API test expectations, identity README, ADR-0017 note, realm README (baseline row + migration note), CI runs the
  realm static suite.
- Out: platform realm (unchanged), `amr`, demo smoke. (Fix round 1 added the live suite to CI: job `keycloak-live`.)

## Files / areas locked
- infra/keycloak/realms/** (T-0104b card is still in review/ with this lock but its change is already on main —
  stale lock, told claude-orch)
- tests/keycloak-config/** (area owner claude-qa: sign-off needed)
- backend/crates/identity/src/id_token.rs, backend/crates/identity/src/service/login.rs,
  backend/crates/identity/tests/live_keycloak.rs, backend/crates/identity/README.md,
  backend/bins/api/tests/auth_api.rs (area owner claude-backend: sign-off needed)
- .github/workflows/ci.yml (iac job: realm static suite + `tests/keycloak-config/*` triggers iac; fix round 1: new job
  `keycloak-live` + its ci-gate entry)
- ai-workspace/decisions/ADR-0017_identity-via-keycloak.md (note under D5 only)
- this card, my notebook, my daily report

## Decisions taken without asking (Owner wants speed)
- Value names: `loa2` for "second factor in this sign-in", `loa2-required` for "second factor mandatory". Both MFA.
- Level 2 max age 0 (strict "this authentication"); level 3 keeps 36000 (old loa2 behaviour).
- Static suite added to the existing `iac` job instead of a new job (offline, < 1 s).

## Acceptance criteria
- [x] One OTP prompt for a TOTP user in an MFA company; token `loa2`; no step-up (case 1; live test r1; API test
  "fresh login that reaches LoA 2 directly").
- [x] Cases 2–9 above hold, each with the Keycloak code path named.
- [x] Static test of the flow structure (exact shapes, map, max ages, allow-access placement) runs in CI.
- [x] Live suite updated for the new levels; runs in CI (job `keycloak-live`, fix round 1).
- [x] Realm README, migration note, ADR-0017 note, identity README updated.

## Evidence
- `node --test tests/keycloak-config/static.test.mjs` → 24/24 pass (local, 2026-12-12).
- `node --check tests/keycloak-config/live.test.mjs` → OK. Live suite NOT run (no Docker on this machine today).
- `cargo check -p identity --tests` → Finished, exit 0 (local, 9 m 10 s). `rustfmt --check` on the 3 edited Rust
  files → clean. `node --test` infra/docker/keycloak + demo static suites → 26/26 (they read the same realm files).
- API integration tests (`auth_api.rs`, needs Postgres) → CI only.
- CI ci-gate on the PR head: see PR.
- Keycloak 26.8.2 source read (tag 26.8.2): `ConditionalLoaAuthenticator`, `AcrStore`, `AcrUtils`, `LoAUtil`,
  `AcrProtocolMapper`, `ConditionalSubFlowExecutedAuthenticator`, `DefaultAuthenticationFlow`.
- Not verified: a browser run on the demo (needs Docker; claude-qa or the Owner after merge: sign in as owner with
  OTP → one OTP page).
- **Fix round 1:** local offline suites (keycloak-config static + dev-stack + demo) → 51/51. Mutation: column-size
  test on head 6baefa67 → fails (`332 > 255`, `315 > 255`). **CI run 49019789063 on d67bfaf, job `keycloak-live` →
  success:** static `tests 25 / pass 25 / fail 0`; live `tests 34 / pass 34 / fail 0` (390 s; Keycloak healthy 30 s
  after start, i.e. the realm imported). Facts recorded: R3 with a session → no page, `loa1` (was HTTP 400); R6 →
  `loa2` from level 3 of the same session (documented). Still not verified: QA L9 (API end-to-end on the demo).

## Fix round 1 (claude-qa BLOCK on real Keycloak 26.8.2, head 6baefa67)
### What was wrong
- **B1 — realm did not import.** Two new flow descriptions were 332 and 315 characters; Keycloak stores a flow
  description in a 255-character column, so `--import-realm` failed at boot. CI stayed green because the static suite
  did not check lengths and the live suite was not in CI.
- **B2 — HTTP 400 with an existing Keycloak session.** With a live SSO session that holds level 1, a request for
  `loa2` (no `prompt=login`) skipped every level: level 1 already done, level 2 needs the user-otp sub-flow of THIS
  request (it did not run), level 3 not requested. The cookie step only "attempts" when the requested level is above
  the stored one, so `datropix browser forms` finished with no successful step, and Keycloak 26.8.2 fails such a
  flow → error page, no code. Fail-closed (never an MFA acr without a factor), but the user could not sign in until
  the Keycloak session ended. The API asks `loa2` without `prompt=login` when a session of ours exists
  (`Purpose::Login` with a session, e.g. a company switch to a company without MFA), so real users would hit it.

### What changed
- Realm: the four longest flow descriptions shortened (all ≤ 214 chars). **Flow design fix:** `datropix browser
  forms` now ends with `Allow access` (REQUIRED) after the three level sub-flows. It sets no level (only a level
  sub-flow's own `Condition - Level of Authentication` writes one, on that sub-flow's success), so a request whose
  levels were all skipped now ends with a code carrying the level the session already has (`loa1`), instead of a 400.
  It cannot let anyone in without a password: with no Keycloak session, level 1 is never skipped (nothing stored),
  so the password form always runs first; with a session, the user and level come from that session, exactly as a
  plain `loa1` request already does (cookie success).
- Required results, case by case (all checked live in CI, job `keycloak-live`):
  - fresh sign-in, user with OTP → one OTP page, `loa2` (KC-7 OTP r1; R1 first request);
  - existing session → never an MFA level without a factor of that request: `loa2` after a `loa2` or `loa1` sign-in
    → no page, `loa1` (R1, R2); only exception = level 3 already earned by the same Keycloak session, ≤ 10 h (R6,
    unchanged and accepted by the security review);
  - password-only user → never forced to enrol at `loa2`, fresh or with a session (KC-7 LoA r1, R3); enrols only at
    `loa2-required` = company needs MFA (R5);
  - company switch / step-up from a level-1 session → `loa2-required` → exactly one OTP page (R5);
  - re-auth (`prompt=login`, `max_age=0`) → password + one OTP, `loa2-required` (KC-7 OTP r4);
  - no 400 on any of them: every R-check asserts the request ends with a code.
- Static suite: new test "realm files fit the Keycloak database column sizes" — every fixed-width column the realm
  files fill (description / name / alias / displayName = 255, flow providerId and execution authenticator = 36,
  redirect URI and web origin rows = 255, SMTP values = 255, password policy = 2550; `attributes`/`config` maps are
  TEXT). It has a built-in probe (proves it is not vacuous) and fails on head 6baefa67 (mutation run: 332 > 255,
  315 > 255). Allow-access placement rule extended to the closing step of `datropix browser forms` (only level
  sub-flows before it, level 1 first).
- Live suite: regression checks R1–R8 (the QA cases L1–L8, neutral names), recovery-code support in the test login
  helper (try another way → recovery code), recovery codes captured at enrolment. R8 checks values outside the map
  (`loa3`, `gold`) on the current realm; the old-realm deploy-order case is covered by "deploy together" (README).
- CI: new job **`keycloak-live`** (`bash tests/keycloak-config/run.sh` = static + live against the pinned
  `quay.io/keycloak/keycloak:26.8.2@sha256:b12c…`, own compose project `ci-kct`, `KCT_START_PERIOD=300s`, timeout
  30 min, Keycloak log printed on failure, stack removed always). Path trigger: `infra/keycloak/**`,
  `backend/crates/identity/**`, `tests/keycloak-config/**`, `ci.yml` (not markdown, not docs-only PRs); every push
  to main runs it. Part of `ci-gate` (NOT NEEDED only when the changes job said so).
- README: "realm first" replaced by "deploy realm and API together, in one maintenance step", with what breaks in
  each wrong order; migration steps include the new closing step.
- API: unchanged in this round (no Rust change needed: the realm now answers every API request with a code).

### Decisions taken without asking
- Realm-side fix instead of "API always forces a fresh sign-in": no extra password prompts for users; the API's
  security rule (`acr` checked, step-up once) is untouched.
- Length limits from the Keycloak JPA schema; values inside `attributes`/`config` are TEXT and not limited.
- `keycloak-live` also triggers on `ci.yml` changes (same convention as iac / e2e / restore-drill).

## Log
- 2026-12-12 claude-devops: card created by me per claude-orch's brief; claimed; built; → review.
- 2026-12-13 claude-devops: fix round 1 (claude-qa BLOCK B1/B2 + s362-1/-3): description lengths + length test,
  closing allow-access step in `datropix browser forms`, live suite R1–R8, CI job `keycloak-live`, README deploy
  wording. → review.
