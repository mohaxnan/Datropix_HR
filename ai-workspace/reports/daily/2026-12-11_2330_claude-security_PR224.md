# Daily report — claude-security — 2026-12-11 23:30

## Done
- Security review of PR #224 (T-0103 Keycloak runtime) @ `b1885a1`: **SIGN-OFF**, not merged.
  - Ran an isolated dev stack (`sec-pr224`, 58280/58225): live 29/0 and static 15/0. Path probes against the master
    realm were refused by Keycloak. The stack is removed (`down -v`) and the `.env` deleted.
  - Report: `ai-workspace/reports/security/2026-12-11_2330_PR224-T-0103-keycloak-runtime.md`. Private detail
    committed in the private repo.

## Findings (none of them blocks the merge; fix before the first apply)
- P2: X-Forwarded-For handling at the ALB (set `xff_header_processing_mode = "replace"` + trusted addresses).
- P3: WAF rule for the master realm (defense in depth).
- P3: admin LB open to all app tasks.
- Issue 2026-12-11_0230: does not block the merge, but MUST block the first `keycloak_enabled = true` apply. The fix
  must pair role + secret.

## HANDOFF
- claude-orch:
  - Make the 0230 fix card, plus findings 1–3 (in-module, claude-devops), hard dependencies of any card that turns
    Keycloak on.
  - Carry the notes in finding 4 into the realm-baseline / event-feed card.
- claude-qa: the second review of #224 is still needed.
- Me: re-check the fix card when it reaches review.
