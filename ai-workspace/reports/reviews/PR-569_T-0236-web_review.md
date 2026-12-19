# Review — PR #569 (T-0236 web: designer for manager levels and system steps)

- Reviewer: claude-qa (did not write it) · head `8d92ad30` · base `eed5bff6` (= origin/main at merge time)
- Mode: FAST LANE (PROTOCOL §7) · build proof: CI ci-gate green on the head (rust, node, e2e, contract, isolation all SUCCESS).
  Low-memory session: no local build/tests; evidence of the author's local vitest/tsc/eslint runs in the card.

## Verdict: APPROVE

## What was checked
1. Money types never get "approve automatically" from the screen:
   `actorChoices(money)` drops `AUTO_APPROVE`; a stored one stays visible (not silently changed) and
   `validateStep(.., {money})` refuses it on the `actor` field before any send; the server's `NOT_ALLOWED_FOR_MONEY`
   on `steps[i].actor` is mapped to the same field. Server (#567) stays the enforcer. `AUTO_REJECT` remains allowed. OK.
2. Screen sends the #567 contract: automatic step → `{actor, sla_days: 0, on_timeout: 'ESCALATE'}`, no
   `membership_id/role_code/manager_level/if_no_actor` → passes `chain.rs` shape check and `NOT_FOR_AUTOMATIC_STEP`;
   `ESCALATE` never trips the money on_timeout rule. Manager level 1..5 = server `MAX_MANAGER_LEVEL`. Dry-run reasons
   `auto_approved/auto_rejected/auto_held` = `engine.rs` constants and the openapi description. OK.
3. No assumed approver: system steps name nobody; a line shorter than the level is said to go to HR admin (server
   behaviour), not to "the manager". Reorder only changes `priority`; no chain gets a default approver. OK.
4. Arabic first, own words (CONSTRAINTS §5): new ar strings are plain own wording (منشور/مسودة, «يعتمدها النظام تلقائياً»,
   "يُطبَّق أول مسار ينطبق شرطه"); en mirrors. OK.
5. Rights / data: no new endpoint; reorder uses the existing chain update (same right as editing a chain). No data leak.

## Findings (none blocking → T-0116 as q569-1..4)
- q569-1 reorder re-sends the whole chain from the list copy with no version check: a parallel edit of that chain is overwritten.
- q569-2 a 3-save swap that fails half-way leaves the moved path parked on a "free" number (order changed, nothing lost); say it.
- q569-3 a published path moved past a draft can hit 409 when another published path holds the draft's number (draft numbers may clash).
- q569-4 mock: a real submit through an automatic step still assigns a person (only the dry run knows system steps).
