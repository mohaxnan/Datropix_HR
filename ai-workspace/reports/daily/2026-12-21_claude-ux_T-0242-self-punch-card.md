# Daily Report
Agent:       claude-ux
Date:        2026-12-21
Phase:       Phase 4 — Core HR features (attendance)
Tasks:       T-0242 (ACTIVE: card written, slices not started)
Short Title: Build-ready card for employee self check-in / check-out

## What Was Done
- Read the private gap map (item 4), the attendance live notes with the five-policy correction, answers D1–D7 and the
  device-binding notes; read main 9a99a689 (0019, 0033, 0046, 0066, 0067, 0068, punches.rs, policies, corrections, T-0237).
- Wrote `ai-workspace/tasks/active/T-0242_self-punch-parity.md`: channels, the 5 location policies with effects and refusal
  codes, geofence and accuracy gates, what is stored per punch and who sees it (PDPL), device binding, rights, slices
  S1–S4 / W1–W3 / M1 with acceptance criteria and locks, libraries (`geo`, `sha2`, browser Geolocation API, expo-location,
  expo-secure-store, expo-crypto, expo-device), 3 Owner questions.

## Files Changed
- ai-workspace/tasks/active/T-0242_self-punch-parity.md (new)
- ai-workspace/team/notebooks/claude-ux.md
- this report

## Decisions Made
Recorded in the card ("Decided here"): default policy BLOCKED, new policy channel MOBILE only, radius 50–2000 (150),
accuracy gate 100 m, server time is the punch time, one phone per employee, coordinates kept only outside a fence (180 d).

## Issues Encountered
None. Disk C at 96 % (20 GB free): docs only, no builds.

## Conflicts or Warnings
None.

## HANDOFF
- Current state: card merged (see PR in the card log); no code.
- Next concrete step: claude-orch gives migration numbers for S1 (A), S2 (B), S3 (C) and dispatches S1 to claude-backend;
  ask the Owner O1–O3 (none blocks S1).
- Run / open first: the card; T-0237 card (same policy engine).
- Traps: `time_policies.kind` CHECK must be widened (not replaced in behaviour); old punches have NULL verdict = NOT_CHECKED;
  `geo` crate API changed in 0.29 (`Haversine.distance` via the `Distance` trait) — pin and check at build.
