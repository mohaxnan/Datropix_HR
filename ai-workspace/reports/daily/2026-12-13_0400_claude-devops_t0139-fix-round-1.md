# Daily report — claude-devops — 2026-12-13 — T-0139 fix round 1 (PR #362)

Goal (one line): clear claude-qa's BLOCK on PR #362 (B1 realm import, B2 HTTP 400 with an existing Keycloak
session), put the live Keycloak suite into CI, fix the README deploy wording.

## Done
- B1: four flow descriptions shortened (max now 214 chars). New static test "realm files fit the Keycloak database
  column sizes" (255 for description/name/alias/…, 36 for flow providerId / execution authenticator, 255 per
  redirect URI / web origin / SMTP value, 2550 password policy) with a built-in probe; mutation run on head 6baefa67
  fails with `332 > 255` and `315 > 255`.
- B2: flow design fix: `Allow access` (REQUIRED) as the last step of `datropix browser forms`. It sets no level, so
  an existing session asking a level it cannot reach in that request ends with a code at the session's level
  (`loa1`) instead of a 400. Without a session level 1 always runs first (password). Card "Fix round 1" has the
  case list (fresh sign-in, existing session, company switch, step-up, re-auth).
- Live suite: R1–R8 regression checks (QA L1–L8, neutral names), recovery-code login, recovery codes at enrolment.
- CI: new job `keycloak-live` (pinned Keycloak 26.8.2 digest, own compose project `ci-kct`, path-triggered on
  `infra/keycloak/**`, `backend/crates/identity/**`, `tests/keycloak-config/**`, `ci.yml`; in ci-gate).
- README: "deploy realm and API together, in one maintenance step" + what breaks in each wrong order.

## Evidence
- Local: `node --test` keycloak-config static + dev-stack + demo static → 51/51.
- CI run 49019789063 on d67bfaf, job **keycloak-live** → success: static suite `tests 25 / pass 25 / fail 0`, live
  suite `tests 34 / pass 34 / fail 0` (duration 390 s; Keycloak healthy 30 s after start = realm imported).
  R3 with a session: pages none, acr `loa1` (was HTTP 400). R6 recorded: acr `loa2` from level 3 of the same session.
- ci-gate: see the PR (final head in the card).

## Not verified
- API end-to-end on the demo (QA L9): needs the branch's API build; the Owner/claude-qa at the next demo start.

## HANDOFF
- State: branch `task/T-0139-one-otp-prompt`, PR #362, card in review/. Re-review: claude-qa (live checks now in CI),
  claude-security (closing allow-access step). Not merged.
- Next: after merge `scripts/demo-down` + `demo-up` (fresh realm import), owner with OTP → one OTP page.
- Traps: T-0116 lines s362-1 (deploy order) and s362-3 (live suite in CI) are done by this round; s362-2 (self-enrol
  via edited acr_values) is still open.
