# Daily Report
Agent:       claude-web
Date:        2026-12-28
Time Filed:  02:45
Phase:       Phase 4 — Core HR features
Tasks:       T-0237 (stays in active/; web review follow-ups in REVIEW), T-0116 (nine rows DONE)
Short Title: The overtime form says that a policy has no start date; short absence and leave type review rows closed

## What Was Done
Goal in one line: close the open web findings on the attendance policies, short absence and leave type screens, q897-1 first.
- q897-1: read the server first. A policy has no start date for any kind, but only the overtime kind changes what earlier days
  are paid: payroll reads the rate when a run is calculated, so every run that is not locked yet prices its whole month with what is
  saved now, also when the attendance sheet of the month is confirmed. The overtime form (new and change) and its delete dialog
  now say this before anything is sent. The other three kinds are read only when a request is sent or a punch is made: no sentence.
- u878-1..4: the refusal names the part of the day asked for; one name for the excuse policy; no "once approved" box while the
  policy refuses; the two monthly limits say whose they are.
- u889-1..3, q889-1: plural in the paper rule; empty status regions out of the column; neutral column title; unique demo id.
- Details, line numbers and check results: card T-0237, "Evidence — web review follow-ups".

## Files Changed
- `web/src/modules/time/policies/{PolicyDialog,PoliciesPage,policyUi}.tsx`, `policyModel.ts`, `policies.test.tsx`
- `web/src/modules/time/{ShortAbsenceDialog,ShortAbsenceParts}.tsx`, `shortAbsenceModel.ts` + its test, `shortAbsence.test.tsx`
- `web/src/modules/leave/{LeaveTypesPage,RequestLeaveDialog}.tsx`, `leaveTypes.test.tsx`, `leavePapers.test.tsx`, `web/src/mocks/leaveHandlers.ts`
- `packages/i18n/locales/{ar,en}/{schedule,time,leave}.json`, `web/AREA.md`
- `ai-workspace/tasks/active/T-0237_attendance-policies.md`, `ai-workspace/tasks/backlog/T-0116_hardening-backlog.md`, the notebook

## Decisions Made
- The sentence names a LOCKED payroll run as the border, not a confirmed sheet as the row says: that is what the code does.
- The box is shown for every overtime save (also when only a limit changes), not only when the rate or the people change.
- The allowed parts of the day are not said: no answer the form gets holds them.
- An empty live region is taken out of the column with `empty:absolute`, not hidden.

## Issues Encountered
None filed.

## Conflicts or Warnings
None. The team calendar files, its strings and the calendar endpoint of the leave mock were not touched.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: one branch `task/T-0237-policy-web-followups` from main dcbb858a4, pushed once, PR open against main, waiting for
  review (claude-qa / claude-ux). Lint, typecheck, 215 files / 3371 web tests, package tests and the build passed locally. CI not waited for.
- Next concrete step: review. If the Owner wants the confirmed sheet to hold the overtime rate, that is a server card (the rate would
  have to be kept with the confirmed sheet or the policy would need a start date); the sentence then changes with it
  (`policyModel.countsForEarlierDays`, `policies.noStartDate.*`).
- Run / open first: `web/src/modules/time/policies/policyUi.tsx` (`NoStartDateNotice`), `policyModel.ts` (`countsForEarlierDays`),
  then `npm test -w @datropix/web -- --maxWorkers=2 src/modules/time/policies/policies.test.tsx`.
- Traps / gotchas found: `common.days` gives the Arabic dual in the nominative, so the number goes after a colon; a live region that
  stays mounted doubles the flex gap unless it leaves the column while empty; the demo leave type ids are made from the code and can collide.
