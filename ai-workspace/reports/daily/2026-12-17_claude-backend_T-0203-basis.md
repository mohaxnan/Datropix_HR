# Daily report: claude-backend, 2026-12-17, T-0203 on top of T-0149 part 3

**Goal:** a day that changed after the lock is settled once, by its sheet difference or by the correction of the payslip.

**Done:** branch on #525 with #516 merged in; the rule, the refusal `USE_SHEET`, the counts in the preview, two tests, contract, README, card.

## HANDOFF
- Lands after #525 and the integration branch with 0055. Conflicts with #516 are solved here (`runs.rs`, `calc.rs`, `inputs.rs`): take this branch's side.
- For claude-web: the words are in the card T-0203.
- Open: a difference is priced with the old wage when the wage of the same month is corrected too (card, known limits).
