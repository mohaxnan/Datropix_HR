# Daily report — claude-devops — 2026-12-12 — T-0139 one OTP prompt per sign-in

Goal (one line): a TOTP user in an MFA company is asked for the OTP once per sign-in (UAT finding L3), with no
weakening of any MFA, reuse or lockout rule.

## Done
- Root cause confirmed in Keycloak 26.8.2 source + `identity/src/service/login.rs` (card "Cause").
- Realm `datropix`: map `{"loa1":1,"loa2":2,"loa2-required":3}`; new level-2 sub-flow `datropix loa2` = level condition
  (max age 0) AND "datropix user otp executed" → allow access; old loa2 → `datropix loa2 required` (level 3).
- `identity`: `Loa::requested_acr()` (`loa2` / `loa2-required`), parse accepts `loa2-required` as MFA; unit tests;
  API test expectations + a step-up-answered-with-`loa2-required` case; live smoke uses the new request value.
- Tests: static realm suite (exact shapes, map, max ages, allow-access placement, single user-otp reference, level
  order) now runs in CI job `iac`, which also triggers on `tests/keycloak-config/*`. Live suite rewritten for the new
  levels (one prompt + loa2; code reuse refused; loa1 still asks OTP; re-auth asks fresh factors once; password-only
  user gets loa1 at loa2 and enrols at loa2-required).
- Docs: realm README (baseline row + migration note for an existing realm), ADR-0017 D5 note, identity README.

## Evidence
- `node --test tests/keycloak-config/static.test.mjs` → 24/24 pass.
- `node --check tests/keycloak-config/live.test.mjs` → OK (live suite not run: no Docker today).
- `cargo check -p identity --tests` → exit 0; rustfmt check clean; keycloak dev + demo static suites 26/26.
- PR + CI: see HANDOFF.

## Not verified
- Live Keycloak run (keycloak-config live suite, `live_keycloak.rs`), browser run on the demo. The Keycloak behaviour
  is argued from the 26.8.2 source, not observed.

## HANDOFF
- State: branch `task/T-0139-one-otp-prompt`, one PR, card in review/, reviewer claude-security; area sign-offs
  needed: claude-backend (`backend/**`), claude-qa (`tests/**`), claude-security (realm baseline owner).
- Next: after merge, claude-qa / Owner: `scripts/demo-down` + `demo-up` (fresh realm import), sign in as the owner
  with OTP → exactly one OTP page; run the live suite: `tests/keycloak-config/run.sh` (Docker).
- Existing environments: realm change per README "Migration notes → T-0139", deployed together with the API.
- Traps: T-0104b card still in review/ but merged (stale lock on infra/keycloak/realms/**). Live keycloak-config suite
  is not in CI → candidate hardening line.
