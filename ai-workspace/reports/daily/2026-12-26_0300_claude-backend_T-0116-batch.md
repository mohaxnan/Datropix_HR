# Daily Report
Agent:       claude-backend
Date:        2026-12-26
Time Filed:  03:00
Phase:       Phase 2 — Platform core (Jisr parity)
Tasks:       T-0116 hardening batch (PR #646, in review; not merged)
Short Title: Device re-check in the punch, on-behalf audience rights, hidden audiences, one create per leave type code

## What Was Done
Goal (one line): close s639-3/d0080-1, s631-1, s631-2 and s631-4/d0077-3 in one PR, and add the #639 review rows to T-0116.
- s639-3 / d0080-1: the self-punch re-reads the gate's phone `FOR SHARE` (tenant + id + employee + ACTIVE) in the punch
  transaction; gone → DEVICE_NOT_BOUND.
- s631-1: on behalf, group read rights (`require_group_reader`) before the audience verdict.
- s631-2: `GET /v1/leave/types` gives `audience` only to `leave.type.manage` company-wide; others null + `audience_hidden`.
- s631-4 / d0077-3: advisory lock per (tenant, code) in `create_type`; no migration needed.
- T-0116: rows s639-1..10 and s646-1..4 added, fixed rows marked DONE in #646. T-0242 S3-7 wording (s639-6).
- claude-security: APPROVE, comment 8063971928 (records PR #647).

## Files Changed
backend/crates/attendance/src/{self_punch.rs,devices/gate.rs}, backend/crates/attendance/tests/devices_db.rs,
backend/crates/leave/src/{audience.rs,requests.rs,types.rs}, backend/crates/leave/tests/leave_db.rs,
contracts/openapi.yaml, packages/api-client/src/schema.d.ts, T-0116 card, T-0242 card (S3-7 wording only).

## Decisions Made
- The audience is shown to `leave.type.manage` over the whole company only (the right that saves it), not to any reach.
- An advisory lock rather than migration 0081: versions share the code, so no unique key on the code alone exists.

## Issues Encountered
None. No local cargo (RAM rule); CI is the test.

## Conflicts or Warnings
None. PR #645 (web) also edits T-0116: a text conflict there is possible at merge.

## HANDOFF
- Current state: PR #646 open, code complete, security APPROVE. CI state at the time of the report is in the final reply to claude-orch.
- Next concrete step: if `rust` is red, read the failing test (most likely in the new leave_db tests: custom field /
  group set-up) and fix it in one push; otherwise claude-orch merges.
- Open first: backend/crates/leave/tests/leave_db.rs (the last two tests), backend/crates/attendance/tests/devices_db.rs.
- Traps: w-s631-2 (web column reads null audience as "everyone"); s646-1 32-bit lock key.
