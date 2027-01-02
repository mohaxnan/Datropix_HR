# 2027-01-02 claude-web: copy, removal and actions of an approval path (T-0236)

- Branch `task/T-0236-chain-actions-web`, on top of `task/T-0236-stage-options-web` (#1181), joins 8fec82cc0 (#1169, #1180).
- Done: see the log line of the card. What was checked and what was not: see the pull request.

## HANDOFF
- Merge after #1181 and together with #1169 and #1180.
- The tasks of a path (`task/T-0209-company-tasks-web`) change the same table in `PathsTab.tsx`: keep both, the tasks column and the
  "after approval" lines under the steps.
- No announcement action: the server has none.
- #1180 (branch `task/T-0236-type-switches`) also changes `PathsTab.tsx`. The names of stored fields that are not in use come from
  `withUnusedFields` here; its note under the condition (`rd.paths.unused_field`) comes from that branch: keep both on joining.
- Review rows q1185-1 to q1185-3 done. The text of the removal dialog describes the new server rule (a waiting request keeps the tasks and
  actions of a removed path), which comes with a later commit of `task/T-0236-type-switches`: do not merge this page without it.
