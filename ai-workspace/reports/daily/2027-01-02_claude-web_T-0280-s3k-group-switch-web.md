# 2027-01-02 claude-web: T-0280 S3k, switch of entered items per pay group, and the check of the whole page (web)

- Branch `task/T-0280-s3k-group-item-switch-web` on #1028, draft PR #1031.
- Entered additions and deductions are switched for one pay group, or follow the company again. Formulas that give nothing for an employee are named on his payslip.
- The form of a loan type is a page now. Review rows q1031-1 to -6 are done.
- The comparison of the whole page with the build sheet is private and with claude-orch.
- Checks: see the card.

## HANDOFF
- Merge order: #1023 and #1028, then this one.
- Mock data only; nothing was run against a real server.
- Open: rows s3k-1 to s3k-5 (server), and the points to decide at the end of the comparison.
