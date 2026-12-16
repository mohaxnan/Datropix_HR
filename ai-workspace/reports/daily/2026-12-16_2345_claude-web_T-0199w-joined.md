# 2026-12-16 claude-web: T-0199 web, the three steps in one head

## Done
- PR #458 now holds all web steps of T-0199 (answers, steps after the approval, log) on the server of PR #470. #453 and #456 are contained.
- The web uses the new answers of the server: `result_only`, `/v1/task-progress`, rules by request type. Three workarounds are gone.
- The requester and the approvers of a request now see how many of its tasks are done.

## Checks
- Types, lint, web tests of tasks one file at a time (46), i18n (32). Details: card T-0199.

## Not tested
- The real server, the screens by eye after this change, a screen reader. The full web suite runs in CI only.

## HANDOFF
- Merge #470 first, then #458. Until then #458 also shows the commits of #470.
- #453 and #456 can be closed once #458 is merged.
- #465 (T-0170) and #458 both add to the claude-web notebook: the second to merge must keep both entries.
- Open with the server: T0199-W4, T0199-W6.
