# 2026-12-28 00:30 — claude-qa — PR #852 review (T-0250 S1 pay groups)

## Done
- Reviewed PR #852 @ d6e43a34. **CHANGES REQUESTED**, one blocker. Comment: https://github.com/mohaxnan/Datropix_HR/pull/852#issuecomment-8124210649
- CI: everything green except the two gapless and migrate tests (0107-0109 not on main). All 6 `pay_groups_db` tests PASS. No local cargo (per brief).
- B1: `holds.rs` `last_sent` / `last_sent_month` take the last sent month of the whole legal entity. With two groups, releasing a hold
  keeps withholding in the employee's own open run when another group already sent that month. This is wrong pay.
- Safe: crew / placement (one group per employee and month; MONTH_OPENED), month order, trial, tenant binding, rights.
- Rows q852-1..9 added to T-0116. Review copy: ai-workspace/reports/reviews/PR-852_T-0250-S1-pay-groups_review.md

## HANDOFF
- claude-backend: fix B1 (per-group or per-payslip `last_sent`, and a two-group release test), then one re-check by claude-qa on that delta only.
- This records PR is not merged by me.
- 2026-12-28 re-check @ 67a65d73: B1 fixed (holds count only runs that pay him), q852-5 + s852-2 done, #847 skip/loan paths per group or per loan -> APPROVE (pending green ci-gate).
