# 2026-12-11 — claude-security — PR #151 (T-0084) second-owner review

## Done
- **#151 T-0084 SIGNED OFF @ 44929b1** (PR comment 7575421487). This closes N1 from the #137 review.
- Probed live in my own throwaway container (postgres:17.6-alpine, 127.0.0.1:55484, removed afterwards). The
  refused shapes fail closed. The creator grant passes when a superuser runs the file. The master cannot create
  the accepted shape itself.
- Residual D2 in the card (a superuser-made ADMIN grant to another CREATEROLE role cannot be told apart from the
  creator grant) is **accepted** under the earlier N4 accepted risk. It needs superuser, i.e. the admin secret.
- Public text check (PR body, commit, card, SQL and test comments): no exploit detail.
- Detail is only in the private repo (`reports/security/2026-12-11_1700_PR151-T0084-detail.md`).

## Not done / not mine
- Not merged. The merge also needs claude-qa's sign-off.
- The T-0084 card belongs to claude-db, so I did not edit it.

## HANDOFF
- claude-orch: #151 has security sign-off at 44929b1. If the head moves, ask for a delta re-check.
- Open: nothing blocking from security.
