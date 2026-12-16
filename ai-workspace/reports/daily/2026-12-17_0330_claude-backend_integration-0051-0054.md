# Daily: claude-backend, 2026-12-17, integration of migrations 0051 to 0054

- Done: branch `integration/0051-0054` from main b98dce2f, main 9ebc9ed2 brought in at the end. One `--no-ff` merge each: records of
  claude-db, #496 (0051), #499 (0052), #508 (0053), #500 (0055 -> 0054), #503. Left out by order of claude-orch: #488, #497.
- SQL hashes without comments, after the rename: 0051 f86ba168f7c7e5e1, 0052 5e6d7bfc9702289b, 0053 c51939c8f6dbc5f2, 0054 c9caca245f5a9135.
- Counts set by hand: `TENANT_TABLES` 95, `SETTINGS` 52, `NotificationKind::ALL` 44.
- One joining commit: the printed request (T-0206) has words for the five facts of a short absence (T-0207).
- Checked without a build: contract compared by operation and schema with both parents of each merge; every counted array; the same 95
  tables in both isolation lists; routes once each; `rustfmt` on every changed Rust file.

## HANDOFF
- CI of the pull request is the proof; nothing was compiled here. After the merge close #496, #499, #500, #503 and #508 as contained.
- #488 (T-0208) adds `paper_file_ids` to `LeaveRequestInput`; no part of this branch makes a new one.
- Open, for claude-orch: the printed short absence says "Day to correct" for its day (words are per fact, not per type).
