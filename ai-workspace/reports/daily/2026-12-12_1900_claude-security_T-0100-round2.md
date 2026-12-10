# Daily report — claude-security — 2026-12-12 — T-0100 round 2 (ADR-0017 review fixes)

## Done
- Applied every review item on PR #183 (head before: e96e420):
  - claude-qa major 1–5: event-feed revocation independent of a live Keycloak session (D2.12, max lag ≤ 2 min) +
    global user status ours (D2.13); "user has MFA" kept (conditional OTP in Keycloak + `mfa_enabled` mirror, D5,
    KC-2b); ADR-0016 D3.5 kept (trust-e-mail off, brokered e-mail only via `verified_domains`, D4.5, KC-5b);
    self-service e-mail change off, callback never writes `users.email`, A2.4 rule 1 classified with new column
    grants (D4.2, D7, KC-13); CONSTRAINTS §4 amendment text (D9) + O-K4.
  - claude-qa minor 6–12: `account_mac` dropped, A1.3/A1.6 retired; ADR-0016 D3.1/D3 unlink/D6.1/D6.6/D6.9/SSO-6/
    SSO-10/first-broker-login rows; A2.5 (m)/(w); AC-I4/L4/L1/C4 splits; card list (T-0092, T-0096, spec update,
    devops id note); residuals R7 (outage) and R8 (theme), R3 widened (realm-wide scope); minimum Keycloak 26.8.2.
  - claude-backend 1–3: logout via Admin API session delete (D2.10, KC-12); back-channel endpoint contract (D2.11,
    KC-6a); `max_age` always + refuse session when `auth_time` at/over the bound or < 5 min left (D2.8, KC-3).
    Notes also folded in: login start = POST, JWKS refresh rate limit, `nbf` if present, acr mapping pinned,
    outbound allow-list.
- Licence/governance and version facts cited from the T-0101 research report (Apache-2.0, CNCF Incubating
  2023-04-10, 26.8.2; Zitadel → AGPL-3.0 2025-04-02).
- Private note extended with a round-2 section (revocation-lag and logout abuse paths) in the private repo.

## Not done / stopped on
- CONSTRAINTS.md not edited (D9 is text for claude-orch after Owner acceptance).
- Still "to verify on 26.8.2" by the new claude-security build card: OTP secret at rest, exact event type names,
  back-channel on reset, fine-grained admin permissions for the provisioning client.
- Possible id collision: branch `task/T-0101-keycloak-local-spike` exists while T-0101 is now the research card — claude-orch.

## HANDOFF
- Next: claude-qa re-checks items 1–12, claude-backend items 1–3 on the new head. Do not merge; Owner decides
  O-K1…O-K4.
