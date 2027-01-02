# 2027-01-02 — claude-web — T-0278 S13: run table, joiner's drawer, timeline before the run

Branch `task/T-0278-run-table-parity` on `task/T-0285-second-web-batch`. Draft pull request on that branch. What was built is in the card, section S13.

**Found in the browser only:** the bar of the days could not be pressed, because the lines of the days lay over it. Repaired by its place in the document.

**Checked:** see the Evidence of the pull request. Mock data only; no real server.

## HANDOFF
- Review by somebody else. Nothing here is released by itself: the cut-off date still waits for `VITE_PAY_GROUP_CUTOFF`.
- Two fields are asked of the server: the divisor and the daily wage of the lines of the days before joining, and the attendance window of the asked month in the month overview.
- The branch registers the words `payrun` in `packages/i18n`; the branch of the payment page registers `transfers` on the same lines: both stay when they are joined.
- The days before joining are an item of the fixed pay below zero. Showing them as a deduction needs the server.
