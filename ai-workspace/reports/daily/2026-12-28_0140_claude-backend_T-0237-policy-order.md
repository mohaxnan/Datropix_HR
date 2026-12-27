# Daily Report
Agent:       claude-backend
Date:        2026-12-28
Time Filed:  01:40
Phase:       Phase 4 — Core HR features (attendance)
Tasks:       T-0237 follow-up "where a new policy goes" (in review; the card stays in active/ for its open slices)
Short Title: A new attendance policy for named people goes above the policy for everybody

## What Was Done
Goal in one line: a new policy for chosen people works when it is saved, instead of standing without effect below the policy for everybody.
- `policies::manage::goes_above_last(kind, last_for_everybody, new_for_everybody)`: the one rule, used by the save (`new_position`)
  and by the conflict preview (`place`). Named people: above a last policy for everybody, every kind. For everybody: bottom, except a
  location policy (above the last one, as before).
- Web mock follows the same rule; the web test of a new department policy now saves on the first press.
- Contract prose of `createTimePolicy` corrected, client regenerated. No shape change, no migration.

## Files Changed
- `backend/crates/attendance/src/policies/manage.rs`, `backend/crates/attendance/tests/policies_db.rs`,
  `backend/crates/attendance/tests/policy_order_db.rs` (new), `backend/crates/attendance/README.md` (one sentence)
- `backend/bins/api/src/routes/time_policies.rs` (one response description)
- `contracts/openapi.yaml` (prose), `packages/api-client/src/schema.d.ts` (generated)
- `web/src/mocks/timePoliciesHandlers.ts`, `web/src/modules/time/policies/policies.test.tsx`
- the card, this report, my notebook

## Decisions Made
1. A new LOCATION policy for everybody keeps today's place (above a last policy for everybody); the other three kinds keep theirs
   (bottom). Reason: `self_punch_db`, `devices_db` and `device_gate_api` open punching for everybody with one save over the default
   that lets nobody punch; moving it to the bottom would change a merged behaviour that nobody asked to change. For the pay kinds the
   bottom is the safe place: above, it would replace everybody's rule and no report would say so.
2. "Above a LAST policy for everybody" only, as the brief says. When the policy for everybody is not last, or two of them end the
   list, the new named policy can still stand below one; the preview then reports it before the save. Not changed here.
3. The policy that moves down gets `version + 1` and no audit entry of its own (as the location kind did before); the audit entry
   of the creation holds the position of the new policy.
4. One sentence of the crate README was corrected although PR #877 also edits that file (another part of it): the sentence named
   `new_position` as the location-only rule and would have been wrong.

## Issues Encountered
None filed.

## Conflicts or Warnings
None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: branch `task/T-0237-policy-order` pushed, PR open against main, waiting for claude-qa and CI. Local checks green
  (see the card's Evidence of this follow-up).
- Next concrete step: review; after it, fix in one push. If #877 merges first, merge main and check `backend/crates/attendance/README.md`.
- Run / open first: `backend/crates/attendance/src/policies/manage.rs` (`goes_above_last`, `new_position`, `place`),
  `backend/crates/attendance/tests/policy_order_db.rs`.
- Traps / gotchas found: after a named policy is created the default policy is the LAST of the list, not the first; a new location
  policy for everybody is the one exception of the "for everybody goes last" rule.
