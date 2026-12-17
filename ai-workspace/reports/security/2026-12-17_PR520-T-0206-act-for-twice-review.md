# Security review: PR #520 (T-0206, giving a step away counts like deciding it)

- Reviewer: claude-security (independent; did not write it). Date: 2026-12-17. Head: 3c5623fb. Fast lane, one round.
- Verdict: **APPROVE**, merged locally with --no-ff (noreply identity). Follow-up of finding s499-1.
- Method: code read only (low memory: no cargo, no Docker, no web tests run). Proof of build/tests = PR CI ci-gate green at the head.

## What was tried (by reading the paths in `approvals/src/stand_in.rs`, `requests.rs`, `notices.rs`, `alerts/src/inbox.rs`)

| Path | Result |
|---|---|
| Give step 1 away, then decide step 2 in place / give step 2 away | refused: `may_take_step` counts own `handed_over` rows on another step (DECIDES_TWICE, field `caller`/`member`) |
| Give step 1 away, then approve step 2 the ordinary way | refused: `check_ordinary_approval` new clause, no "taken" precondition |
| ... through his delegate (approve on his behalf) | refused: `on_behalf_of` is in `sides` |
| Decide/approve step 1, then give step 2 away | refused: caller now goes through `may_take_step` |
| Decider of a later step alone gives step 1 away | refused LATER_STEP (`caller`) |
| A gives to B, B gives the same step back/onward | allowed (same step, one decision); B or A on step 2 then refused |
| Returned and resent request | new round: earlier rows do not count (intended) |
| Payroll run, preparer gives a step away | refused PREPARED_THE_RUN (`caller`, test added); guard covers opener, calculation, review/send, entries written/changed/removed/imported |
| Company with 2-3 people, ordinary path, nothing taken over | unchanged: new clause only fires on `handed_over` rows |

## Names in the notice

- Approver: `actor` + `given_to` employee names; he was the waiting approver and reads both on the request history. Acceptable.
- Delegate of the approver (today): same notice kind, `StepTakenBy::default()` → no actor, no given_to (test asserts). He learns only the
  fact on a request he could already open as delegate; no new reach is granted by the notice (`entity_id` only; reading the request still
  goes through `requests::get` reach). Not told when he acted, got the step, or is a party.
- Other tenants: inbox under RLS, unchanged.

## Not blocking (to T-0116 as q520-*)

- q520-1 Authority used through a delegate is not counted as the principal's own: D approves step 1 on behalf of A (actor D,
  `on_behalf_of` A); A (holding act_for) may then give away or decide step 2 in place, and somebody may give step 2 to A.
- q520-2 An ordinary approval by a payroll preparer is checked only when a step of the round was taken over (#528 extends the guard).

## Not checked

Nothing compiled or run here; web client not touched in this PR beyond generated types; #528 (open, extends PreparersGuard) not merged
here, its conflict is for its own merge.
