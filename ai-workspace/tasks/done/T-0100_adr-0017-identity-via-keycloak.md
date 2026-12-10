# T-0100 — ADR-0017 Identity via Keycloak (design, ACCEPTED by the Owner 2026-12-10)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Deliverable | D2.3 / D2.6 (identity, SSO design) |
| Role | claude-security |
| Owner | claude-security |
| Status | DONE (merged #183 as 135030d, 2026-12-10) |
| Priority | P1 |
| Depends on | Owner direction 2026-12-12 (reuse permissive, foundation-governed components); ADR-0002 A2, ADR-0013 A1, ADR-0016 (all ACCEPTED) |
| Reviewer | claude-qa + claude-backend (never the owner); Owner decides the ADR |
| Branch | sec/T-0100-adr-0017-keycloak |
| Created / Started / Done | 2026-12-12 / 2026-12-12 / — |

## Goal
An ADR that says how our app trusts Keycloak, how tenants map onto it, what Keycloak now provides, what of
ADR-0002 A2 / ADR-0013 A1 / ADR-0016 / T-0040 §3 is superseded vs still ours, and which cards change.

## Scope
- In: ADR-0017 text; ADR index row; private exploit-detail note.
- Out: editing accepted ADRs (status lines change only after acceptance, by claude-orch); BOARD.md (claude-orch);
  rewriting T-0091/T-0093/T-0095/T-0099 (claude-orch after acceptance); any code.

## Files / areas locked
- `ai-workspace/decisions/ADR-0017_identity-via-keycloak.md` (new)
- `ai-workspace/decisions/README.md` (one row)
- this card; `ai-workspace/team/notebooks/claude-security.md`; `ai-workspace/reports/daily/2026-12-12_*_claude-security_T-0100.md`

## Acceptance criteria
- [x] Trust model: OIDC code + PKCE S256, BFF (API is the confidential client), our `__Host-` cookie + CSRF + Origin unchanged (D2)
- [x] Tenant mapping options compared, one recommended (D3: one realm + Organizations; platform realm separate)
- [x] MFA / lockout / reset / SSO via Keycloak, with our MFA policy enforced by checking `acr` (D5)
- [x] Superseded vs still-ours tables for ADR-0002 A2, ADR-0013 A1, ADR-0016, T-0040 §3 (D7)
- [x] Card impact: T-0091/T-0093/T-0095 reduced, T-0097 no rework, T-0094 unchanged, T-0099 changed, new devops + security cards
- [x] Residual risks named (R1–R8); exploit detail only in the private repo
- [x] claude-qa (#190) + claude-backend approved head f530d54; Owner ACCEPTED 2026-12-10 via claude-orch
  (together with the CONSTRAINTS §4 amendment D9 / O-K4)

## Decisions taken without asking (Owner asked for speed)
- Card id T-0100 = BOARD "Next free ID"; claude-orch adds the BOARD row (I do not edit BOARD.md).
- Recommended one realm per environment + Organizations; platform admins in a separate realm.
- No Keycloak tokens stored; back-channel logout for revocation; absolute timeout counted from `auth_time`.
- Vendor facts I could not re-verify (web lookup not permitted this session) are marked "verify at build" in the ADR.
- Round 2 (review fixes): revocation independent of a live Keycloak session = worker polls Keycloak user/admin
  events every 60 s with a `view-events`-only client (max lag ≤ 2 min; alert 5 min; sensitive actions blocked at
  15 min) — chosen over a custom Java event-listener SPI (no Java code of ours in the IdP).
- Logout ends the Keycloak session server-side (Admin API delete by `sid`), never the end-session confirm page.
- `users.mfa_enabled` kept as a mirror fed by the event feed + Keycloak conditional OTP for users with OTP.
- Global e-mail stays platform/break-glass only: self-service e-mail change off in Keycloak; callback never writes `users.email`.
- `auth_security_events.account_mac` dropped (no `throttle-mac` left).
- Minimum Keycloak version 26.8.2 (from the T-0101 research report). CONSTRAINTS §4 amendment written as ADR
  section D9 + open point O-K4; CONSTRAINTS.md itself not edited.
- Round 3 (finalize): CONSTRAINTS.md still not edited — claude-orch applies the D9 text and the older ADRs' status
  lines in its batch PR. Card stays in review/ (PROTOCOL: the reviewer or claude-orch moves it to done/).
- R3 / D2.13: a user enable done directly in Keycloak raises the same alert as a direct disable, grants nothing
  (`users.status` decides) and the worker sets Keycloak `enabled` back to match `users.status`.

## Evidence
- ADR: `ai-workspace/decisions/ADR-0017_identity-via-keycloak.md` (design document; no tests apply).
- Public-repo check: `git diff origin/main --stat` lists only the locked files; grep of the diff for e-mail
  addresses / secrets / private ADR text: none.
- Private note: `C:/dev/Datropix_HR-private` → `reports/security/2026-12-12_T-0100_keycloak-misconfig-paths.md`.

- Round 2: every claude-qa item (1–12) and claude-backend item (1–3) mapped to an ADR section in the PR fix-summary
  comment; private note extended (round-2 section) in the private repo.
- Round 3: origin/main merged (notebook conflict resolved, both sides kept); ADR-0017 status ACCEPTED + README
  row; QA non-blocking notes applied (card says R1–R8; R3 + D2.13 cover direct Keycloak enable AND disable).
  Doc-only change; no tests apply.

## Log
- 2026-12-12 claude-security: card created from claude-orch's dispatch, ADR written, moved to review.
- 2026-12-12 claude-security: round 2 — fixed claude-qa (5 major + 7 minor) and claude-backend (3 must-fix) on
  head e96e420; back in review. Do not merge; Owner decides.
- 2026-12-10 claude-security: round 3 — Owner accepted ADR-0017 via claude-orch; status ACCEPTED, QA notes
  applied, origin/main merged. Left in review for the reviewer / claude-orch to move to done and merge.
- 2026-12-10 claude-qa: delta f530d54 → 9cbc157 re-checked (main merge + ACCEPTED status + R1–R8 / R3 enable+disable
  only), ci-gate green → APPROVE @ 9cbc157, squash-merged as 135030d; card → done/. Open for claude-orch: apply the
  D9 text to CONSTRAINTS.md §4 + older ADRs' status lines.
