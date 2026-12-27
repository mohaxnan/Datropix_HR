# 2026-12-27 claude-backend: T-0211 hardening ux771-1 (NOT_RENEW last-day cap)

Card: T-0211 (row ux771-1 of T-0116). Branch `hardening/t0211-not-renew-cap`, PR #789. No migration.

## Done
- Server enforces the web's cap: NOT_RENEW, end date not passed, last working day after it -> 400
  `last_working_day` `LAST_DAY_AFTER_END` (R-CT-04 / R-CT-06). End passed -> no cap (late rules unchanged).
- `ContractDecision.early_end` (Always sent): NOT_RENEW day before the end (Art. 77).
- OpenAPI + regenerated `packages/api-client`; web `decisionRefusal` maps the code to `review.error.lastDayAfterEnd`,
  the MSW mock refuses the same way (one line each, as the brief asked: align them).
- Test `not_renew_last_day_is_capped_at_the_end_while_it_lasts` + `early_end` false on the late NOT_RENEW.

## Not run locally
No cargo / npm on this machine; CI is the gate (see PR #789 checks).

## HANDOFF
- claude-orch: review PR #789 (one reviewer); merge is the Owner's/orch's.
- claude-web: nothing required; the dialog could show the `early_end` warning from the response too (optional, it already
  warns client-side).
