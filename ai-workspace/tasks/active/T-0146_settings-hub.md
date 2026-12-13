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

## Part A — backend decisions (claude-backend 2026-12-13; D1–D5 approved by claude-orch)
| # | Decision | Why |
|---|----------|-----|
| A1 | Change right of a key = `platform.settings.update` **or** the group's module permission (LEAVE `leave.type.manage`, PAYROLL `payroll.component.manage`, ATTENDANCE `time.shift.manage`, DISCIPLINE `discipline.rule.manage`). Other groups (GENERAL, DATES, WORK_DAYS, SECURITY, TODAY, ALERTS, SETUP) stay `platform.settings.update` only. | Orch rule "nobody loses a right the spec does not take": the settings.update holder (owner) keeps every key. Effect with default roles: HR_ADMIN (holds the 4 module codes) may now change the leave / attendance / discipline keys — that is spec D2 itself. SECURITY never follows a module code and keeps `security_alert.setting.update`. |
| A2 | Read of a group = `platform.settings.read` or a change right on it. `GET /v1/tenancy/settings` lists only readable groups (403 when none). The old service `list_settings` (alerts module) is unchanged. | Spec 08 §5.2; alerts keeps its exact behaviour. |
| A3 | PATCH: no change right on any group → plain 403 before validation (as before); otherwise unknown / invalid keys 422 first, then keys outside the caller's groups → 403 with `changes[i].key` NOT_ALLOWED, nothing written. The PATCH answer lists the readable groups only. | Same denial behaviour as before; field errors name keys, never values. |
| A4 | `payroll.late_deduction` / `payroll.late_allowance_minutes` → group ATTENDANCE (names unchanged). PAYROLL is therefore empty today; its card shows `changed_count` 0. Payroll reads the values at calculation time only, so locked months never change. | Spec 08 §5.2 group move. |
| A5 | New key `setup.checklist_hidden` (group SETUP, boolean, default false), changed with `platform.settings.update` (owner). Not "owner only" by role check — no new code (D2). | |
| A6 | `work.ramadan_ranges` and `time.notify_on_publish` are NOT defined here: T-0144 owns them (contract 10272b5a, group WORK_DAYS). Whoever merges second moves `time.notify_on_publish` to group ATTENDANCE (spec 08 §2.3) — one line in `SETTINGS`. | No key defined twice. |
| A7 | Meta per key (`changed_at`, `changed_by`) from the latest `tenancy.setting.update` / `security_alert.setting.update` audit event of the key (new `audit::latest::latest_per_field`, no column). `changed_by` = `{membership_id, display_name_ar, display_name_en}` (names from the linked employee, null when none) — the spec's `display_name` split per language like every other name in the API. `can_change` added per key so the web knows read-only mode. | 0008 rule: who-changed lives in audit. |
| A8 | New layer-4 crate `settingshub` (`hub`, `setup`, `settings`): composes tenancy/audit/access/people/leave/attendance/payroll with the CALLER's permissions (a 403/404 of a module = the item is left out). Section visible = its read or change code at scope ALL, or a readable key group; hidden sections are not returned and not counted. No section → 403. Default roles: hub = OWNER, HR_ADMIN, HR_OFFICER. | Spec D1; layer rule (tenancy cannot call people). |
| A9 | `list_count` only for ORG (org units) and POSITIONS (positions) — the two the spec's copy has. Other list sections null. `last_changed_*` only for key sections. | Smallest useful build. |
| A10 | `GET /v1/settings/setup` needs `platform.company.update` (owner + HR_ADMIN by default; `platform.settings.update` is owner-only). Steps: 1 ≥ 1 legal entity · 2 weekend days set (effective value non-empty) · 3 ≥ 1 holiday in the current Gregorian year (the holidays API is per Gregorian year) · 4 ≥ 1 org unit · 5 an active default shift (T-0144 patterns: the second merger maps this to the default pattern) · 6 a user (not the system) changed a leave type at least once (audit `leave.type.version_create`) · 7 ≥ 1 GOSI rate · 8 ≥ 2 active users · 9 always done: OWNER/HR_ADMIN cannot sign in without MFA under either policy. Each step only when its section is visible; `section` returned per step for the [فتح] link. | D4: computed, never ticked. |

## Evidence (filled by owner before moving to review/)
- Test command + result:

## Log
- 2026-12-12 claude-ux: card created with spec 08 (screens, controls, copy, API gaps, decisions D1–D5 for orch).
- 2026-12-13 claude-backend: part A claimed (branch task/T-0146-settings-hub from main 71381a29). Contract commit first
  (SettingGroup + ATTENDANCE/SETUP, SettingView meta, `/v1/settings/hub`, `/v1/settings/setup`).
