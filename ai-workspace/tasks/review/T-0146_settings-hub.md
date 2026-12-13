# T-0146 — Settings hub: one searchable place for every company setting

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — built locally (Owner exception #26) · wave 1 of the parity plan |
| Deliverable | Settings hub, section pages, setup checklist (spec `ai-workspace/specs/ux/08-settings-hub.md`) |
| Role | claude-backend (part A: tenancy group permissions, meta, hub + setup endpoints) → claude-web (part B) |
| Owner | claude-backend (part A) |
| Status | REVIEW (part A) · part B open (claude-web) |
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
- Part A (claude-backend). Machine limit (< 1 GB free RAM, Owner rule): only `cargo check` locally; tests run in CI.
- `cargo check -p tenancy --tests -j 1` → OK, no warnings (7 min). `cargo check -p settingshub --tests -j 1` → OK, no
  warnings (also re-checks `alerts`, `payroll`, `people`, `leave`, `attendance` against the new tenancy).
- `npm --prefix contracts/tools run generate` → client regenerated from the contract (lint passed). Drift check vs the
  server document (needs the api binary) → CI.
- Spec 08 §9 checks covered by part A tests (run in CI):
  - check 2 (module owner: own keys only, 403 NOT_ALLOWED per key): unit `tenancy::settings::tests::rights_matrix_per_group`,
    `each_group_has_the_change_permission_of_spec_08`; DB `tenancy_db::setting_rights_follow_the_key_group_and_meta_comes_from_audit`
    (shift officer; the spec's payroll example has no PAYROLL key left after the A4 move); hub cards
    `settingshub::tests::a_payroll_officer_sees_only_his_pay_cards`.
  - check 3 (hidden cards, no counts): `settingshub` `decide` tests + `hub` returns only visible sections; matrix
    `permission_matrix` GET `/v1/settings/hub` = HR roles, `/v1/settings/setup` = owner + HR_ADMIN.
  - check 4 (default / changed / last changed): DB test above (`changed_at`, `changed_by.membership_id`).
  - check 5 (security changes still raise the security alert): unit `security_settings_are_audited_as_security_alerts`
    + DB test above (`security_alert.setting.update`).
  - check 6 (holidays step) / setup: computed in `settingshub::setup` (A10) — no DB test of the steps yet (logged
    nowhere else; QA may add one).
  - Matrix: new cases + `settings_hub_codes_exist` (every hub / group code is in the registry → no new codes).
  - Checks 1, 7, 8 are web (part B).
- Not tested: setup steps end-to-end against data; changer names (needs an employee linked to a membership).
- **CI green on 9c738b37** (PR #379, run 49048560014: rust, contract drift, node, e2e, isolation, ci-gate). Ran and
  passed: `setting_rights_follow_the_key_group_and_meta_comes_from_audit`, `rights_matrix_per_group`,
  `each_group_has_the_change_permission_of_spec_08`, settingshub 3 unit tests, `settings_hub_codes_exist`,
  `attendance_rule_keys_follow_the_shift_permission`, `every_default_role_against_every_endpoint` (hub = HR, setup =
  admins), `company_admin_flow_is_audited_isolated_and_logs_no_values` (now asserts the meta over HTTP).
- CI fix rounds (own failures): web admin fixture got the 3 new SettingView fields (web/src/test/adminFixtures.ts —
  one fixture function, outside my zone, same precedent as T-0140); stale client after a description edit; clippy
  `map_entry`; matrix one-row-per-operation; tenancy API test shape. Merged main (#376) once — notebook conflict only.

## Log
- 2026-12-12 claude-ux: card created with spec 08 (screens, controls, copy, API gaps, decisions D1–D5 for orch).
- 2026-12-13 claude-backend: part A claimed (branch task/T-0146-settings-hub from main 71381a29). Contract commit first
  (SettingGroup + ATTENDANCE/SETUP, SettingView meta, `/v1/settings/hub`, `/v1/settings/setup`).
- 2026-12-13 claude-backend: part A built (decisions A1–A10). Lock extension (own zone, recorded): new crate
  backend/crates/settingshub/**, backend/crates/audit/src/latest.rs (+ lib.rs mod line), backend/Cargo.toml / Cargo.lock,
  tenancy tests. Part A → review (fast lane: claude-qa + claude-security for the rights mapping). Part B stays open
  for claude-web.
