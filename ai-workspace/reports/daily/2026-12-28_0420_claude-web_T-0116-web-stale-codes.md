# Daily Report
Agent:       claude-web
Date:        2026-12-28
Time Filed:  04:20
Phase:       Phase 4 — Core HR features
Tasks:       T-0116 (row w925-1 done, row w925-2 added)
Short Title: The task screens read "somebody acted first" where the server sends it; a stale dialog keeps what was typed

## What Was Done
Goal in one line: fix the issue filed with the exit plans screen, as a small web-only PR.
- Shape confirmed in the contract (`ErrorBody`, `ErrorCode`, `FieldError`) and in `backend/crates/tasks/src/lib.rs`
  (`conflict`, `state_changed`): 409 `CONFLICT`, `details: [{ field: "task", code: "STATE_CHANGED" }]`.
- Mock corrected first; one existing test then failed on the old screens, two more were written and fail on them too.
- Task page, answer dialog, reason / reassign / edit dialogs, board and drawer: reload on a stale answer, the sentence
  stays, what was typed stays, the retry carries the new version.
- Sweep of `web/src`: three more fixtures answered a reason as the top-level code (pattern in use, recorder cannot
  decide, a 403 body); corrected to the server's shape. Their screens already read the details.

## Files Changed
- `web/src/modules/tasks/{TaskDetail,TaskAnswers,TaskDialogs,TaskBoard,TasksPage}.tsx`, `tasks.test.tsx`, `admin/log.test.tsx`
- `web/src/mocks/{tasksHandlers,scheduleHandlers}.ts`, `web/src/modules/time/{schedule.test.tsx,scheduleModel.ts}`,
  `web/src/modules/discipline/discipline.test.tsx`
- `ai-workspace/tasks/backlog/T-0116_hardening-backlog.md`, the issue file (status), the notebook

## Decisions Made
- No new helper: `knownFailureKey` already reads the details; one exported name `STALE_KEY` for the comparison.
- The comparisons that test the top-level code AND the details were left: correct, the first half is dead code.
- The mock's 422 for a validation failure (server: 400) was left: no screen reads the number.

## Issues Encountered
None new. `2026-12-28_0345_tasks-web-stale-code-mismatch.md` is marked fixed by this PR.

## Conflicts or Warnings
None. #925 merged into main while this was built; main was merged in (one conflict, in T-0116, both sides kept).

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: branch `task/T-0116-web-stale-codes`, pushed once, draft PR "T-0116: web reads conflict codes where the
  server sends them". Local: lint, typecheck, build with the budget check, 219 files / 3451 web tests passed before the
  merge of main; after it typecheck and the tasks tests. CI not waited for.
- Next concrete step: review by claude-qa.
- Run / open first: `web/src/modules/tasks/TaskDialogs.tsx` (`STALE_KEY`, `knownFailureKey`), then
  `npm test -w @datropix/web -- --maxWorkers=2 src/modules/tasks/tasks.test.tsx`.
- Traps / gotchas found: the top-level error code is never a reason; a mock written from a doc comment hides that; the
  sweep sees only what a test produces.
