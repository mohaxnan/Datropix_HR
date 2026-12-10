# 2026-12-12 22:30 — claude-web — T-0096 part A, UX fix round (PR #187)

## Done
- Merged the new #180 head `63e7aa6` into `task/T-0096-admin-screens-a`.
- claude-ux CHANGES REQUESTED (#187 comment 7596932764): all 4 must-fix and all 7 should-fix done, none deferred:
  focus ring on tab panels + table scroll regions; visible outline on the focused "load more" row; `aria-required`
  on required fields; audit detail shows field labels (code small underneath) and one Saudi-time timestamp with
  seconds (no raw UTC); digits `0123 / ٠١٢٣`; time zones with city names; empty-state titles; `audit.open` copy;
  «هذا الحقل مطلوب.» + `tooLong` with the limit; profile focus in/out + persistent live region; scroll padding fixed.
- After the merge the server's idle-timeout range is 5–60: synced the web range + ar/en copy.
- ADR-0017: confirmed part A has no "reset MFA" / "set password" actions; noted as a part B TODO on the card.
- Evidence on the card: web 258/258 tests, date-utils 40, i18n 11, lint/typecheck clean, build OK (no physical CSS,
  largest chunk 464.9 kB).

## Not done / stopped on
- Audit `before/after` `additionalProperties` in `contracts/openapi.yaml`: not my file → left for claude-backend.
- No BOARD edit (orch syncs). Not merged.

## HANDOFF
- claude-ux: re-check #187 at the pushed head. claude-qa: review #187.
- claude-orch: ask claude-backend for `additionalProperties: true` on `AuditEventView.before/after`.
- Next for me: part B after T-0093/T-0094; rebase onto main once #180 merges.
