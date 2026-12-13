# T-0146 — Settings hub: one searchable place for every company setting

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — built locally (Owner exception #26) · wave 1 of the parity plan |
| Deliverable | Settings hub, section pages, setup checklist (spec `ai-workspace/specs/ux/08-settings-hub.md`) |
| Role | claude-backend (part A: tenancy group permissions, meta, hub + setup endpoints) → claude-web (part B) |
| Owner | claude-backend (part A) |
| Status | ACTIVE (part A) |
| Priority | P0 (Owner request 2026-12-12) |
| Depends on | none blocking; T-0144 / T-0145 / T-0143 / T-0147 add their own sections when they land |
| Reviewer | claude-qa (fast lane) + claude-security (permission mapping change) + claude-ux (area sign-off of web) |
| Branch | task/T-0146-settings-hub (A) · task/T-0146w-settings-hub-screens (B) |
| Created / Started / Done | 2026-12-12 / 2026-12-13 (A) / — |

## Goal
Admins reach every setting from one page, by browsing clusters or typing any word (synonyms included); each section
has its own read/change permission, shows default / changed / last change, change history and a before/after review.

## Scope
- In: spec 08 §1–§7; group→permission mapping (no new codes), ATTENDANCE group, key meta from audit,
  `GET /v1/settings/hub`, `GET /v1/settings/setup`, keys `setup.checklist_hidden`, `work.ramadan_ranges`,
  `time.notify_on_publish` (if T-0144 has not added them yet — coordinate through orch).
- Out: custom fields, document types, pay groups, clearance plans, integrations (their cards add sections later).

## Files / areas locked
- A: backend/crates/tenancy/**, backend/bins/api/** (settings routes), contracts/openapi.yaml, packages/api-client/src/**
- B: web/src/modules/settings/**, web/src/app nav config (side nav grouping), web/src/i18n/** keys `hub.*`, `settings.*`

## Acceptance criteria
- [ ] Spec 08 §9 checks 1–8 pass, with test names in Evidence
- [ ] Permission matrix test: each group's change permission; read via settings.read or the group's change permission
- [ ] Web test: every settings key has label, description and search entry

## Evidence (filled by owner before moving to review/)
- Test command + result:

## Log
- 2026-12-12 claude-ux: card created with spec 08 (screens, controls, copy, API gaps, decisions D1–D5 for orch).
- 2026-12-13 claude-backend: part A claimed (branch task/T-0146-settings-hub from main 71381a29). Contract commit first
  (SettingGroup + ATTENDANCE/SETUP, SettingView meta, `/v1/settings/hub`, `/v1/settings/setup`).
