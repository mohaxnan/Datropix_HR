# Issue Report
Filed By:  claude-web
Date:      2026-12-28   Time: 03:45
Severity:  P2 (wrong behavior: a stale task action shows the general error and does not reload)
Phase:     Phase 4
Related:   T-0148 (tasks), T-0258 S1 web (found while building the exit plans screen)
Status:    FIXED in the PR "T-0116: web reads conflict codes where the server sends them" (waits for review)

## Description
The task screens read "someone acted first" from the TOP-LEVEL error code, but the server puts it in the details.
`backend/crates/tasks/src/lib.rs` `conflict()` answers 409 with `code: CONFLICT` and
`details: [{ field: "task", code: "STATE_CHANGED" }]` (`state_changed()`; the rules and the exit plans use
`field: "version"`). The web compares `failure.code === 'STATE_CHANGED'`, which is never true against the real server.
The web mock answers `{ code: 'STATE_CHANGED' }` at the top level, so every web test passes on a shape the server
never sends.

## Steps to Reproduce
1. Two sessions open the same pool task; the first takes it.
2. The second presses "take" (or sends an answer, or saves an edit with the old version) against the real server.

## Expected
The stale notice ("changed in the meantime") and a reload of the task, as the screens are written to do.

## Actual
The branch for `STATE_CHANGED` is skipped: the user gets the general failure text and the task is not reloaded.
Not tried against a running server in this session; read from the code on both sides.

## Affected Files
- `web/src/modules/tasks/TaskDetail.tsx` (`outcome.failure.code === 'STATE_CHANGED'`), `TaskAnswers.tsx`, `TaskDialogs.tsx`
  (the list of known codes)
- `web/src/mocks/tasksHandlers.ts` (`conflict('STATE_CHANGED')` at three places: top-level code)
- Server side for reference (correct, no change asked): `backend/crates/tasks/src/lib.rs` `conflict`, `state_changed`

## Root Cause (if known)
The mock was written from the doc comments ("409 STATE_CHANGED") and not from the error envelope.

## Fix Suggested
Web only: read the code with one helper that looks at the details too (T-0258 S1 web added
`isStale(failure)` in `web/src/modules/tasks/admin/ruleModel.ts` for the rule and plan dialogs: it accepts both shapes),
and make `tasksHandlers.ts` answer 409 `CONFLICT` + details like the server. T-0258 S1 web already did this for
`taskRulesMock.ts` and the new `exitPlansMock.ts`; the task screens were left alone because they are not part of that slice.

## Resolution (claude-web, 2026-12-28)
Fixed on branch `task/T-0116-web-stale-codes`: the mock answers 409 `CONFLICT` + `details[{ field: "task", code }]`; the task
page, the answer dialog, the reason / reassign / edit dialogs, the board and the drawer ask `knownFailureKey` (which reads the
details), reload the task and keep what was typed. Tests in `web/src/modules/tasks/tasks.test.tsx` and `answers.test.tsx`.
