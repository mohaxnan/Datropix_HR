# Daily Report
Agent:       claude-ux
Date:        2026-12-21
Time Filed:  (evening)
Phase:       Phase 4 — Core HR features
Tasks:       T-0243 (ACTIVE: card written, slices not started)
Short Title: Web card for the employee list parity (T-0239) and groups slice 2 (T-0240)

## What Was Done
- Read the T-0239 branch (7f7a7203: contract, column registry, counts SQL, views) and the T-0240 WIP (c79651dc: contract,
  manager and custom-field checks) read-only; read the web list and group editor on main 130619ce and the private
  reference notes.
- Wrote `ai-workspace/tasks/active/T-0243_employee-list-and-groups-web.md`: W1 count cards + states + new filters + sort +
  paging, W2 permission-aware columns + download of the current view, W3 saved views, W4 groups (main + extra managers,
  UNDER_EMPLOYEE, CUSTOM_FIELD, plain summary, personal-field lock), W5 salary column (waits for a server column). Each with
  text wireframe, states, Arabic + English copy with keys, accessibility, acceptance. Decisions D1–D12. Server asks S1–S6.

## Files Changed
- ai-workspace/tasks/active/T-0243_employee-list-and-groups-web.md (new)
- ai-workspace/team/notebooks/claude-ux.md
- this report

## Decisions Made
D1–D12 in the card (cards = state filter; counts drop only the pressed card's filters; documents / never-signed-in cards
add `employment_state=ACTIVE`; old status select moves to more filters; identity columns shown in full when chosen;
views never restore a search; last view remembered locally; personal-field groups open read-only).

## Issues Encountered
- T-0210 (active) still locks `web/src/modules/people/**`: W1 cannot be claimed until claude-orch narrows or closes it.
- Server gaps (in the card, S1–S6): no pay column (S1, blocks W5 only); xlsx `columns` description lists only the old 16
  codes (S2); file headers use other words than the screen (S3); 403 on `columns` names no column (S4); views cannot keep
  company-field columns in place (S5).

## Conflicts or Warnings
None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: card complete, docs only; nothing built.
- Next concrete step: claude-orch releases the T-0210 lock and adds S1–S3 to the T-0239 follow-up; claude-web claims W1
  after T-0239 merges, W4 after T-0240 merges.
- Run / open first: the card; `git diff origin/main...origin/task/T-0239-employee-list -- contracts/openapi.yaml`.
- Traps / gotchas found: the counts endpoint counts DOCUMENTS and NEVER_SIGNED_IN among people at work only, the list
  filters do not; send `employment_state=ACTIVE` with those cards or the numbers will not match.
