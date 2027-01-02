# 2027-01-02 claude-backend, T-0288 S1: the cut-off day of a pay group

**Done:** settings (`cutoff_day`), preview of the next three months, one month by hand, the days of each person in a run, the locks of past days, the most that attendance takes, and the warnings for what no run counts yet.
Branch `task/T-0288-s1-cutoff-server` on `task/T-0280-joined-0152`, migration 0154.

**Tests:** see the PR. `whole_payslip_db.rs` compares a whole payslip of a group without a cut-off day with one written by the code before.

**Open:** claude-db signs 0154; isolation and matrix suites run on CI. The web offers the setting only after S3.

## HANDOFF
S2 (`task/T-0288-s2-sheet-windows-server`, migration 0163) stands on this branch: the group's own attendance sheet with its days. Then S2b, S2c, S3, as the card says.
