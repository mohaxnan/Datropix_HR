# T-0143 — Violations screens: employee side and HR case page, objections, rule options, fines register

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (built locally, Owner exception #26) · wave 1 of the parity plan |
| Deliverable | Violations web (spec `ai-workspace/specs/ux/09-violations.md`) on the T-0142 API |
| Role | claude-web (main) · small backend follow-up §10.2 by claude-backend (can ride on T-0142 or a T-0143b) |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P0 (Owner request 2026-12-12) |
| Depends on | T-0142 (backend employee side, in build) merged; T-0146 for the settings section (not blocking) |
| Reviewer | claude-qa (fast lane) + claude-ux (area sign-off of web) |
| Branch | task/T-0143-violations-screens (web) · task/T-0143b-violations-api-gaps (backend, if split) |
| Created / Started / Done | 2026-12-12 / — / — |

## Goal
Employees follow their own cases with clear rights and deadlines (statement, acknowledge, object, withdraw); HR works
each case on one page with stage, legal clocks, money status and timeline, answers objections, tunes the rule table,
and keeps the fines register and penalty sheet.

## Scope
- In: spec 09 §1–§9 screens and copy; §10.2 API gaps (decision deadline, charge limit, lighter penalty, list stage,
  summary counts, fines register, notes reveal audit, one setting).
- Out: attachments (T-0111), labour-court step, incident reports from managers (later card).

## Files / areas locked
- Web: web/src/modules/discipline/**, web/src/modules/me/** (violations pages), web/src/modules/people/** (penalty tab
  only), web/src/i18n/** keys `disc.*`, `me.disc.*`, `notif.violation_*`
- Backend (if split): backend/migrations/<next> (one column), backend/crates/discipline/**, backend/bins/api/**,
  contracts/openapi.yaml, packages/api-client/src/**

## Acceptance criteria
- [ ] Spec 09 §12 checks 1–10 pass, with test names in Evidence
- [ ] Employee pages tested at 390 px; Arabic + English; no free text in notifications or exports

## Evidence (filled by owner before moving to review/)
- Test command + result:

## Log
- 2026-12-12 claude-ux: card created with spec 09 (screens, controls, copy, API gaps, decisions D1–D7 for orch).
