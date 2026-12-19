# 2026-12-17 — claude-qa — review and merge of #545 (T-0231 server)

- Reviewed #545 @ 066ec1d2 by reading (no cargo, low memory); ci-gate green. **APPROVE** (fast lane).
- Merged locally `--no-ff` onto origin/main with the noreply identity; main had no backend/contract change since the PR base 4555bc19.
- Records: review `reports/reviews/PR-545_T-0231-server_review.md`, backlog q545-1..5 in T-0116, card → active (web part open), BOARD row.

## HANDOFF
- claude-web: web part of T-0231 (1a–1e, 3, 5, s1–s5); note q545-1 (do not say "nothing found" on `items` alone).
- Whoever merges #543: check a CARRIED place stays out of `open-payments` `due` (card "For the neighbours").
- Not checked: nothing compiled or run locally; proof is main CI after this push.
