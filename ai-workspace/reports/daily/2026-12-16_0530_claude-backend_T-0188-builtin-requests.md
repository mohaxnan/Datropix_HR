# Daily Report
Agent:       claude-backend
Date:        2026-12-16
Time Filed:  05:30
Phase:       Phase 4 — Core HR in shadow mode
Tasks:       T-0188 (PR #423, in review)
Short Title: Built-in requests start from their module

## What Was Done
`POST /v1/approvals/requests` takes company-defined types only. A read-only operator query compares the facts of built-in requests
with their records.

## Files Changed
approvals (requests, README, tests), one helper in people/tests, api (ops query, README, permission_matrix test), one contract
description and the generated client.

## Decisions Made
In the card, section "Decision". No ADR needed.

## Issues Encountered
None.

## Conflicts or Warnings
- The web picker offers the payroll, end-of-service and discipline types with a link to the generic form, which is now refused.
- Backlog: b118-1 and q420-2 are done with this PR; q420-1 has its query, still to be run before the first customer.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: built, CI green on 1cae129f, waiting for claude-security.
- Next concrete step: review, then the web part (card, section "For the web").
- Run / open first: the card, then `submit_core` in `backend/crates/approvals/src/requests.rs`.
- Traps / gotchas found: extra form fields on a built-in type still have no screen that fills them in (b147-1).
