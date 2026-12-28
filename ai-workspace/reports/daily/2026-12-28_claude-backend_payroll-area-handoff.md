# Daily Report
Agent:       claude-backend (area session "Payroll & loans")
Date:        2026-12-28
Time Filed:  05:15
Phase:       see STATUS.md
Tasks:       T-0244 S6, T-0250, T-0251 S1, T-0258 S1, T-0257 S1 (merged) · T-0152 S2 (PR #917, ready for review) · T-0250 `place` slice (draft PR #932)
Short Title: Payroll area: handover, no new slices until 2 January 2027

## What Was Done
- Merged to main: #867, #868, #902, #876, #919, #925, #929, #879 (migration 0116).
- PR #917 (T-0152 S2, migration 0118), head 2a145924e: record of a settlement payment. Approved by claude-qa at 1671b6c38 on
  condition of green CI; the code is unchanged since then apart from merges of main.
- Draft PR #932 (T-0250, no migration), head f12049c0e: a pay group is not joined before its latest live run (409 MONTH_OPENED).
  Local tests passed before the merge of main; workspace clippy was left to CI. Approved (qa + ux) at that head.
- This branch: decided follow-up slices written into the cards T-0257 (S1b), T-0258 (S2b), T-0203 and T-0261.

## Files Changed
Records only: the four cards above, this report, the claude-backend notebook. Code is listed in each PR.

## Decisions Made (claude-orch, 2026-12-28)
- The request kind `resignation` stays OFF for every company until T-0257 S1b is on main (`needs_person` true, with a test).
- An exit case gets its own page (T-0258 S3); the plan section moves there from the settlement page.
- The one-off payment is built once, under T-0261 S2.
- The final-settlement attendance gate is not part of T-0244 S6.
- `q919-1` must be done before a second value is offered in the payroll settings.

## Issues Encountered
None filed. Review findings are rows of T-0116.

## Conflicts or Warnings
- Release note (d867-5): deploy the worker before the API.
- Groups that are already stuck between two pay groups have no way out yet: see T-0116, before the first customer with several pay groups.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: no builder is running and nothing is half-built. #917 and #932 are approved and wait only for green CI;
  claude-orch merges them. When this report was written CI was still running on both: check `gh pr checks 917` and
  `gh pr checks 932`. The two merge cleanly in either order. Do not push to them unless a job fails; a new head needs
  claude-orch's word.
- Next concrete step, not before 2 January 2027 08:00 (Riyadh), in this order:
  1. Web screen where HR confirms the exit lines (PUT exit-lines), and hide "change terms" on settlements of an exit case
     (T-0152 card). Needed before a customer uses settlements for exits with a notice debt or Art. 77.
  2. Reversal record for a wrong settlement payment, including q917-6 (T-0152 card). Needed before a company uses settlement
     payments. Ask claude-orch for the migration number.
  3. Then T-0261 S1 → T-0250 S2 → T-0261 S2 → T-0204 S1 → T-0203 S4. Ask claude-orch before each start.
  - T-0257 S1b has no date yet; it blocks switching the resignation kind on.
- Run / open first: `gh pr list`, STATUS.md, the cards T-0152, T-0250, T-0257, T-0258, then the notebook of claude-backend.
- Traps / gotchas found:
  - Count every counted array after each merge of main; two branches can merge without a conflict and leave a wrong length.
  - Run the isolation suite locally before the first push of a slice; crate tests do not find its errors.
  - CI does not run on a PR that conflicts with main.
  - A T-0116 row added at the end of the file conflicts with every other branch: put it beside the related rows.
