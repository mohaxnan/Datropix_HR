# T-0147 — Request designer: custom request types with form, audience, paths and follow-up

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — built locally (Owner exception #26) · wave 1 of the parity plan |
| Deliverable | Request type designer, request picker and dynamic form (spec `ai-workspace/specs/ux/10-request-designer.md`) |
| Role | claude-backend (part A: migration + approvals crate + contract) → claude-web (part B: screens) |
| Owner | claude-backend (part A) |
| Status | ACTIVE (part A backend) |
| Priority | P0 (Owner request 2026-12-12) |
| Depends on | T-0113 (approvals engine, merged); T-0145 for custom roles as step actors (not blocking) |
| Reviewer | claude-qa (fast lane) + claude-db (migration) + claude-ux (area sign-off of web) |
| Branch | task/T-0147-request-designer (A) · task/T-0147w-request-designer-screens (B) |
| Created / Started / Done | 2026-12-12 / 2026-12-13 / — |

## Goal
HR creates company request types without a developer: own form fields (with versions), who may submit, approval
paths using form answers, timeouts, notifications after approval; employees find and fill them on any device.

## Scope
- In: spec 10 §1–§7 screens; §8.2 DB, API, answers validation, audience, limits, dry-run, templates (§8.4).
- Out: attachment field (T-0111), follow-up tasks (T-0148), multi-choice in conditions.

## Files / areas locked
- A: backend/migrations/<next number> (reserved by orch), backend/crates/approvals/**, backend/bins/api/** (approvals
  routes), contracts/openapi.yaml, packages/api-client/src/** (generated), tests/isolation registry rows
- B: web/src/modules/approvals/**, web/src/i18n/** keys `rd.*`, `requests.*`, `approvals.*`

## Acceptance criteria
- [ ] Spec 10 §10 checks 1–10 pass, with test names in Evidence
- [ ] `answers` never appear in logs, notifications or exports (test); facts stay scalar-only
- [ ] Isolation test for `approval_form_versions`; contract first; publish audited

## Evidence (filled by owner before moving to review/)
- Test command + result:

## Log
- 2026-12-12 claude-ux: card created with spec 10 (screens, controls, copy, API gaps, decisions D1–D8 for orch).
