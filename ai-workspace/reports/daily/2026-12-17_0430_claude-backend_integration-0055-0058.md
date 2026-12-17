# Daily: claude-backend, 2026-12-17, integration of migrations 0055 to 0058

- Done: branch `integration/0055-0058` on top of `integration/0051-0054` (72b32e5e, PR #521), with main 93b76a7e. One `--no-ff` merge each: #516 (0055),
  #509 (0056), task/T-0150-s2-receipt (0058 -> 0057), #517, #519 (0059 -> 0058), and the four records branches.
- SQL hashes after the rename: 0055 b5e407f644529463, 0056 10b4f584674bc65e, 0057 fb96afa49cdc94ae, 0058 7c21fe27627572d8.
- Joining commits: a deleted run gives its corrections back, with the count in the preview (new field `corrections`) and four tests;
  the correction lines are no wage of the paying month for the hints about special limits, with one test.
- Counts: `TENANT_TABLES` 98, `SETTINGS` 53, `NotificationKind::ALL` 49.
- Checked without a build: contract by operation and schema against both parents of each merge, every counted array, every struct literal
  against its struct, the same 98 tables in both isolation lists, `rustfmt`.

## HANDOFF
- CI of the pull request is the proof; nothing was compiled here. The branch contains all of PR #521. After the merge close #509, #516, #517, #519 and
  #521 as contained.
- Next on top of this: T-0154 B3 and T-0149 part 3 (#525).
