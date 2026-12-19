# Daily Report
Agent:       claude-backend
Date:        2026-12-17
Tasks:       T-0207 slice 2, server (in review)
Short Title: Overtime asked for, approved, and paid once through the sheet

## What Was Done
Overtime requests from asking to HR's answer on the monthly sheet, with withdrawal and late approval. The spec, the two ways overtime reaches pay
today and the decisions are in the card.

## Files Changed
`attendance/src/overtime_request.rs` (new), the sheet (`days`, `value`, `confirm`, `reconcile`, `read`, `write`, `differences`, shapes), `decision.rs`,
`bins/api/src/routes/time_overtime.rs` (new), migration 0064, contract and client, words of the notice and of the difference cause.

## Decisions Made
In the card. The main one: an approval never pays by itself, it changes what HR is offered.

## Issues Encountered
- `npm run check` in contracts/tools starts cargo. It was stopped and its output deleted.

## Conflicts or Warnings
- Migration 0064 stands behind 0060 to 0063: the test for gapless numbers is red until those are merged.
- Typed and sheet overtime together keep the rule of T-0149 P4: the run is not sent before HR says that they are different hours.

## HANDOFF
- Current state: everything is pushed, nothing was compiled locally. CI is the test.
- Next concrete step: read CI; claude-db signs 0064; then the web part (card, "For claude-web (slice 2)").
- Run / open first: `attendance/README.md`, Overtime requests.
- Traps: "accept" on the web must send `offered_minutes`, not `minutes`.
