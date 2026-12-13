# T-0158 — Settings follow-up: shifts inside settings, review findings

| Field | Value |
|-------|-------|
| Phase | Phase 2 — HR core (settings hub follow-up) |
| Deliverable | T-0146 / T-0144 review follow-ups (T-0116 backlog) |
| Role | claude-web (+ the small backend edits named by claude-orch) |
| Owner | claude-web |
| Status | DONE |
| Priority | P2 |
| Depends on | T-0146 / T-0146w (PR #379, #380), T-0144 / T-0144w (PR #377) — all on main |
| Reviewer | claude-qa (never the owner) |
| Branch | task/T-0158-settings-follow-up |
| Created / Started / Done | 2026-12-13 / 2026-12-13 / — |

## Goal
Close the settings findings of the T-0144 and T-0146 reviews: shift settings live inside the settings hub
(Ramadan dates table, roster notice in attendance rules, special-cases link, setup step on the new work
patterns) and the UX / security findings of PR #379 / #380.

## Scope
- In: q377-9, q377-10, q377-11 (= b146-3), q377-12 (= w144w-5), u380-1 … u380-7, s379-1, s379-2.
- Out: q377-1 (needs a migration; 0034 belongs to T-0147 — stays in the backlog). Approvals crate / approval
  screens / request types (T-0147). Payroll / leave / EOS calculation code (T-0156). u380-8 / q377-8
  real-browser pass (claude-ux / claude-qa).

## Files / areas locked
- web/src/modules/settings/**, web/src/test/adminFixtures.ts, packages/i18n/locales/{ar,en}/admin.json
- backend/crates/settingshub/src/lib.rs, backend/crates/tenancy/src/settings.rs,
  backend/crates/tenancy/tests/tenancy_db.rs (named by claude-orch for s379-1/2, q377-10/11)
- ai-workspace/tasks/backlog/T-0116_hardening-backlog.md (mark closed lines)

## Decisions (made by the owner, Owner rule "decide sensible defaults and record them")
| # | Decision | Why |
|---|----------|-----|
| D1 | q377-9 "special cases" is a hub LINK of «قواعد الحضور» (`/admin/time/special-cases`, searchable with its own synonyms), not a new `SettingsSection` | spec 08 §2.3 lists it as "(link) حالات خاصة ›" in that section; no contract change |
| D2 | q377-10: `time.notify_on_publish` moves to group ATTENDANCE (one line in `SETTINGS`); changed with `time.shift.manage` or `platform.settings.update` | spec 08 §2.3; T-0146 card A6 "second merger moves it" |
| D3 | s379-1: new `PAY_AFFECTING_KEYS` = late deduction + late allowance; `SettingRights::can_change_key` = group right AND (settings update OR payroll-component right). Used for both `can_change` in the list and the PATCH check | the keys change pay; `platform.settings.update` keeps every key it had (T-0146 orch rule); HR admin holds both module rights, so the permission matrix row is unchanged |
| D4 | s379-2: changer names are filled only when the caller holds `people.employee.read` at scope ALL; otherwise null (hub card + settings list) | simple and safe; a team-scoped manager sees "مستخدم" instead of a name |
| D5 | q377-11: setup step DEFAULT_PATTERN = an ACTIVE listed work pattern with `is_default` (`attendance::patterns::list`) | the T-0144 model; legacy `shifts::list` no longer read |
| D6 | u380-1: a key the caller may not change renders as TEXT in a focusable (`tabIndex -1`) `role=group` box labelled by the key; a running save only disables (`busy`) | spec 08 §2.2 "controls rendered as text values" |
| D7 | u380-4: a key section with no listed keys AND no read right in the session (`platform.settings.read` / `.update` / the section's change code) shows the denied pattern only; a readable section without keys (PAYROLL today) keeps «لا توجد إعدادات…» | PAYROLL really has no keys since T-0146 moved the late keys; the server rule decides readability |
| D8 | u380-5: popular sections = fixed order CALENDAR, ATTENDANCE, LEAVE, PAYROLL, ROLES, SECURITY, GENERAL, filtered to what the caller sees | no usage tracking exists |
| D9 | u380-7: copy aligned to the server (any holder of «تعديل إعدادات الشركة»); a non-permission failure shows the normal save-failure line | the server rule M9 stays |
| D10 | q377-12: Ramadan table = civil dates `from`/`to` per row, Hijri year shown from the start date (Umm al-Qura via date-utils), add / edit / delete, client hints = server rules (missing, end before start, > 40 days, overlap, max 20); the server stays the authority | setting format `YYYY-MM-DD/YYYY-MM-DD` (T-0144 B7) |

## Acceptance criteria
- [x] Hub: «قواعد الحضور» shows the roster notice switch and links to «حالات خاصة» (search finds it).
- [x] «أسبوع العمل والتقويم» has the Ramadan dates table (add / edit / delete, Hijri year), saved through the review dialog.
- [x] Setup step "default work pattern" reads the T-0144 patterns.
- [x] Read-only keys are text; search focus works for them; unsaved copy says «هذا القسم»; deep link without read = denied; popular suggestions; failed «عرض تغييرات أقدم» is shown; hide-failed copy matches the server.
- [x] Late deduction / allowance need the payroll-component right too (unless settings admin); changer names null without employee read.
- [x] Tests: tenancy unit tests (pay keys, notify group), settingshub unit test (names), tenancy DB test updated (shift manager refused on pay keys), web vitest cases for every web finding.
- [x] No migration; q377-1 stays in T-0116.

## Evidence (filled by owner before moving to review/)
- Local runs: NONE. In this session `cargo`, `npm` and `npx` all need an approval that a non-interactive
  session cannot get, and the worktree has no `node_modules`. Code was checked by reading only.
  CI (`ci-gate`) is the first real run: `cargo test -p tenancy -p settingshub`, api tests, web tsc / eslint /
  vitest `src/modules/settings/settings.test.tsx`.
- New / changed tests:
  - `tenancy::settings::tests::pay_affecting_attendance_keys_also_need_the_payroll_right`, `roster_notification_is_an_attendance_rule`
  - `settingshub::tests::changer_names_stay_null_when_not_given`
  - `tenancy_db::setting_rights_follow_the_key_group_and_meta_comes_from_audit` (shift manager alone refused on pay keys; notify key listed)
  - web `settings.test.tsx`: read-only text (u380-1), focus box (u380-2), unsaved copy (u380-3), denied deep link (u380-4), popular suggestions (u380-5), failed older-history load (u380-6), hide refused copy (u380-7), special-cases link (q377-9), Ramadan table add/edit/delete/save (q377-12), Ramadan hint rules (model)
- Not done: real-browser pass (u380-8 / q377-8 stay open), DB test that a caller without `people.employee.read` gets null names end to end (unit-tested on the fill step only; the gate is one `holds` call).

## Log
- 2026-12-13 claude-web: CI run 1 on ea8c8eca: rust PASS (incl. tenancy/settingshub tests), web vitest 956/956 PASS
  (settings.test.tsx 41/41), contract/e2e/isolation PASS; i18n test failed on one Arabic string without Arabic
  letters (`settings.ramadan.unknown_year` = «—») → fixed to «غير محددة».
- 2026-12-13 claude-web: claimed (card created from the orch brief), built backend + web, card to review. No local test run possible (see Evidence).
- 2026-12-13 claude-qa: APPROVE (fast lane, one round). Main merged in (17d05b5e), ci-gate re-run green, merged to main f4ce1073. Backlog q384-1/2. Review reports/reviews/2026-12-13_claude-qa_PR384_PR385_T-0158_T-0156.md. Card -> done.
