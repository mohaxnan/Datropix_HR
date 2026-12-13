# T-0146w — Settings hub, web (part B of T-0146)

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — built locally (Owner exception #26) · wave 1 of the parity plan |
| Deliverable | `/admin/settings` hub, section pages, change history, review on save, setup checklist (spec `ai-workspace/specs/ux/08-settings-hub.md`) |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE (review APPROVE by claude-ux, fast lane, 2026-12-13; merged to main --no-ff) |
| Priority | P0 (Owner request 2026-12-12: "settings are practically non-existent") |
| Depends on | T-0146 part A (PR #379, contract 5cac5adf) — this branch is stacked on its head b8da7d19 + origin/main |
| Reviewer | claude-qa (fast lane) + claude-ux (area sign-off of web) |
| Branch | task/T-0146w-settings-hub-web (worktree `.claude/worktrees/web-t0146`) |
| Created / Started / Done | 2026-12-13 / 2026-12-13 / — |

## Goal
One place for every company setting: browse by cluster or type any word (Arabic or English, synonyms, letter
forms folded); each section shows default / changed / last change per key, change history, a before → after
review on save; a computed setup checklist. Everything configurable that already exists is reachable from it.

## Files / areas locked (recorded; all inside claude-web's zone)
- web/src/modules/settings/** (new hub, section pages, views, search, catalog; old `SettingsPage.tsx` removed)
- web/src/app/App.tsx, web/src/app/layout/NavLinks.tsx, web/src/app/routePermissions.ts, web/src/app/routing.test.tsx
- web/src/lib/myPermissions.test.tsx (menu now has one «الإعدادات» entry)
- web/src/modules/leave/LeaveAdminPage.tsx (`?tab=holidays` deep link — lock extension, one line)
- web/src/mocks/settingsHandlers.ts + mockApiClient.ts (mock mode), web/src/test/adminFixtures.ts
- packages/i18n/locales/{ar,en}/admin.json (`hub.*`, `settings.*`), packages/i18n/test/i18n.test.ts (2 template keys)
- tests/e2e/specs/narrow-screens.spec.ts (10 new routes at 390 px), web/AREA.md

## What is in the hub (every configurable thing the product has today)
| Cluster | Section → opens | Lists / links inside (searchable on their own) |
|---------|-----------------|-----------------------------------------------|
| الشركة والهيكل | ملف الشركة والكيانات → `/admin/company` · الهيكل التنظيمي → `/people/org` · المسميات الوظيفية → `/people/positions` | الكيانات النظامية |
| الوقت والحضور والإجازات | عام والتاريخ → `/admin/settings/general` · أسبوع العمل والتقويم → `/admin/settings/calendar` · أنماط الدوام → `/admin/time` · قواعد الحضور → `/admin/settings/attendance` · الإجازات → `/admin/settings/leave` | العطل الرسمية (`/admin/leave?tab=holidays`), الورديات والحالات الخاصة, توزيع الورديات, أنواع الإجازات |
| الرواتب والمستحقات | قواعد الرواتب → `/admin/settings/payroll` · مكوّنات الأجر والتأمينات → `/admin/settings/pay-components` (GOSI rates, NEW view) · نهاية الخدمة → `/admin/settings/eos` (EOS rules, NEW view) | نسب التأمينات, قواعد نهاية الخدمة |
| الإجراءات والنماذج | أنواع الطلبات والموافقات → `/admin/request-types` · المخالفات والجزاءات → `/admin/settings/discipline` · قوالب الخطابات → `/admin/letter-templates` · العهد → `/custody/assets` | مسارات الموافقة, جدول المخالفات (`/discipline/table`) |
| الأمان والتنبيهات | الأدوار والصلاحيات → `/admin/roles` · الدخول والأمان → `/admin/settings/security` · التنبيهات → `/admin/settings/alerts` · سجل التدقيق → `/admin/audit` | من يستطيع ماذا؟, مقارنة دورين, أيام التنبيه وأنواعه (`/admin/alerts`) |
Every key the server returns has a section page (21 keys; `setup.checklist_hidden` is set from the checklist).

## Decisions (claude-web, defaults chosen for speed — Owner rule)
| # | Decision | Why |
|---|----------|-----|
| W1 | Which cards show = `GET /v1/settings/hub` (server, scope ALL). The web adds nothing and counts nothing hidden. `USERS` is dropped client-side: there is no users list page yet (only `/admin/users/<id>/access`). | Spec D1, no dead ends. |
| W2 | Side nav: the 10 admin entries collapse into ONE «الإعدادات» entry, marked current on any of those pages (`also` list). Their addresses are unchanged. | Spec §4 D3. |
| W3 | The menu lists «الإعدادات» for an ADMIN code only (a section's change code or a `platform.*` read — `HUB_MENU_CODES`, test-locked to `routePermissions`). Plain module reads (`approvals.type.read`, `leave.request.read`, …) are held by managers/employees and the server gives them no section → they would land on "denied". Deep link still works for anyone. | Differs from spec §1 "everyone who may open at least one section" — the read codes include employee-level ones. |
| W4 | `/admin/settings/<slug>` is an alias for EVERY section: key sections render here; list sections redirect (replace) to their page; unknown slugs go back to the hub. `/settings` → hub. Old addresses unchanged. | "Old addresses keep working"; no dead page. |
| W5 | Save always goes through the review dialog «مراجعة التغييرات» (before → after per key, "(الافتراضي)" marker, "تؤثر على"), focus on Cancel; a SECURITY change adds the security-alert note. Replaces the old security-only confirm. | Spec §2.2. |
| W6 | History drawer reads `GET /v1/audit/events?entity_type=tenant_setting` (100 per page, "older" button) and filters to the section's keys in the browser; filter by setting. 403 → plain note naming «عرض سجل التدقيق». | No per-section history endpoint (see M2). |
| W7 | Read-only mode per key from `can_change`; page note `settings.readonly_by` names the section's change permission (label from `hub.perm.*`). | Contract A7 gives `can_change`. |
| W8 | Search: static index built in the browser from the visible sections, their links and the keys `GET /v1/tenancy/settings` returns (so a key of a hidden section is never offered). Synonyms live in i18n (`hub.syn.*`, `hub.key_syn.*`), each list carries Arabic AND English words, so either language matches in either UI language. Normalisation per §6.2 (+ ؤ→و, ئ→ي). Rank: label prefix → label contains → all words in label → synonym → description. | D5. |
| W9 | Arriving from search: `?focus=<key>` → scroll, focus the control, 2 s ring (no motion). | §1, WCAG 2.4.3. |
| W10 | Mobile: clusters are accordions (first open) below `md`, cards become one-line rows with a chevron, search sticky, setup bar compact with a ring. Drawers are full width at 390 px. | §1 mobile, §7. |
| W11 | GOSI rates and EOS rules: VIEW ONLY pages (newest first, version in force marked, "needs verification" badge). The contract has the POST endpoints; the forms are a follow-up (M3). | Owner asked to surface what exists; forms are a bigger build. |
| W12 | ALERTS section shows ALERTS + TODAY keys; the two list keys (`alerts.lead_days`, `alerts.disabled_kinds`) are shown read-only there with a link to the existing editor `/admin/alerts`. | Reuse the existing editor, no second one. |
| W13 | Weekend key Arabic label changed to «أيام الراحة الأسبوعية» (spec §9 check 1 wording). | Spec copy. |
| W14 | «آخر ما فتحته»: last 5 sections in `localStorage` (`datropix.settings.recent`, try/catch). | §1. |

## Contract vs spec — differences and missing pieces (the contract wins; NO endpoint invented)
| # | Spec says | Contract / reality | What the web does |
|---|-----------|--------------------|-------------------|
| M1 | `changed_by.display_name` | `display_name_ar` / `display_name_en` (null when no employee) | Name in the UI language, falls back to the other, then «مستخدم». |
| M2 | History "for this section's keys" | Only the general audit list (`platform.audit.read`), no key/section filter | Client filter (W6). A module owner without audit read cannot see history → **missing endpoint**: `GET /v1/settings/history?section=` readable with the section's read right. |
| M3 | Section pages for pay components / EOS rules | `GET`+`POST /v1/payroll/gosi-rates`, `GET`+`POST /v1/eos/rules` | View only now; add-version forms = follow-up card. |
| M4 | `work.ramadan_ranges` table, `time.notify_on_publish` switch | Not in this contract (T-0144 owns them) | Not shown. When T-0144 merges they appear automatically in «أسبوع العمل والتقويم» / «قواعد الحضور» (group mapping); the Ramadan year table control is still to build. Labels/synonyms to add then. |
| M5 | `PAYROLL` keys section | Group empty after the A4 move | Page says "no settings of its own yet" + links to GOSI rates and EOS rules. |
| M6 | Special cases (PR #378) link | Not on main | Link «الورديات والحالات الخاصة» points to `/admin/time`; point it at the special-cases page when #378 merges. |
| M7 | USERS section (`/admin/users`) | No users list page in web | Hidden (W1). |
| M8 | `list_count` for every list section | Only ORG, POSITIONS | Other list cards show no count. |
| M9 | Hide checklist: owner | Server allows `platform.settings.update` only | Refusal shows «تعذّر إخفاء القائمة…». |
| M10 | Values in `<bdi>` in review lines | Strings interpolated by i18next | Not done — backlog. |
| M11 | Loan rules, asset categories in settings | No API at all (fixed in code, see below) | Not shown; listed below as input. |

## Fixed values in the backend a company would expect to set but cannot (input for the next cards)
Scan of `backend/crates/**` (excluding the 22 settings keys and data already editable by API). "Law" = labour-law
ceiling: a setting may only be stricter.
| Module | Fixed value | Where | A company wants |
|--------|-------------|-------|-----------------|
| Payroll | Overtime = hourly wage + 50 % of hourly basic (Law Art. 107) | payroll/src/calc.rs:261 | own rate (e.g. 150 % of full wage), weekend/holiday rate, minimum block |
| Payroll | `DAYS_PER_MONTH_BASIS = 30` | payroll/src/calc.rs:19 | day-wage divisor (30 / calendar days / 26) |
| Payroll | deduction cap = half the wage (Law Art. 93) | payroll/src/calc.rs:135 | lower cap (e.g. one third) |
| Payroll | proration by calendar days, no cut-off day | payroll/src/runs.rs:708 | proration method, payroll cut-off day |
| Payroll | `GosiRegime` 3 fixed regimes | payroll/src/gosi.rs:42 | GCC nationals regime |
| Loans | `MAX_INSTALLMENTS = 120` | loans/src/loans.rs:36 | policy max (12/24 months) |
| Loans | `MIN_PRINCIPAL = 100` halalas, `MAX_PRINCIPAL = 1e9` | loans/src/loans.rs:33-35 | min / max loan, max as multiple of salary |
| Loans | only limit = Art. 93 half-wage budget | loans/src/payroll.rs:6 | max installment % of salary, eligibility after N months, one active loan |
| People | `MAX_PROBATION_DAYS = 180` (Law) | people/src/contracts.rs:22 | default probation length (e.g. 90) |
| People | `ContractType` {Fixed, Indefinite} | people/src/contracts.rs:34 | part-time, temporary, seasonal |
| People | `DocumentType` 8 fixed types | people/src/documents.rs:39 | own document types (T-0151) |
| People | `DEFAULT_EXPIRY_WINDOW_DAYS = 60` | people/src/documents.rs:26 | "expiring soon" window |
| Today | `PROBATION_WINDOW_DAYS = 30`, `DEFAULT_WINDOW_DAYS = 90` | today/src/board.rs:21,24 | how far ahead the board looks |
| Discipline | `LOOKBACK_DAYS = 180` (Law Art. 68), `STEPS = 4` | discipline/src/rules.rs:14,16 | repeat window (shorter), number of escalation steps |
| Discipline | `MAX_DEDUCTION_BP = 50000` (5 days), `MAX_SUSPENSION_DAYS = 5` (Law Art. 70) | discipline/src/rules.rs:18,20 | stricter caps |
| Discipline | `DAYS_PER_MONTH = 30` | discipline/src/rules.rs:22 | day-wage divisor |
| Discipline | `OBJECTION_DAYS = 30`, `ANSWER_DAYS = 15`, `DECISION_DAYS = 30` | discipline/src/deadlines.rs:18,20,54 | internal targets shorter than the law |
| Discipline | `DISCOVERY_WINDOW_DAYS = 30` (Law Art. 69) | discipline/src/violations.rs:35 | stricter only |
| Letters | `LetterType` 5 fixed types; no validity period | letters/src/lib.rs:120, verify.rs | own letter types; "valid for N days" |
| Custody | `AssetCategory` 9 fixed categories | custody/src/assets.rs:45 | own asset categories |
| Custody | `MAX_BACKDATE_DAYS = 366` | custody/src/assignments.rs:28 | backdating limit |
| Attendance | punch window 4 h before / 8 h after / 20 h max | attendance/src/compute.rs:21-25 | window for night / long shifts |
| Attendance | late counted in full past grace, no rounding | attendance/src/compute.rs:8,265 | rounding (15 min), deduct only the excess |
| Attendance | `MAX_GRACE_MINUTES = 240`, `FUTURE_TOLERANCE_MINUTES = 5` | attendance/src/shifts.rs:29, punches.rs:28 | device clock drift |
| Attendance / jobs | UTC+3 hard-coded | attendance/src/compute.rs:19, jobs/src/schedule.rs:23 | branches outside KSA (`general.timezone` exists but is not used there) |
| Approvals | `MAX_SLA_DAYS = 90`, `MAX_MANAGER_LEVEL = 3`, `MAX_STEPS = 20` | approvals/src/chain.rs:14-16 | deeper manager chains |
| Approvals | no reminder before an SLA runs out; delegation `MAX_DAYS = 366` | approvals/src/timeout.rs, delegations.rs:24 | reminder N days before; delegation length |
| Leave | `MAX_SPAN_DAYS = 366`, `MAX_ADJUSTMENT_X100 = 36600`, `SICK_WINDOW_DAYS = 365` (Law Art. 117) | leave/src/requests.rs:33, balances.rs:29, law.rs:18 | request length; rolling vs calendar year |
| Documents | `MAX_PDF_BYTES = 2 MB` | documents/src/lib.rs:34 | upload size |
| Attendance import | `MAX_LINES = 20000`, `MAX_FILE_CHARS = 1.5M` | attendance/src/csv_import.rs:18, punches.rs:30 | bigger device exports |
| Alerts | 17 fixed notification kinds (on/off exists via `alerts.disabled_kinds`; no per-kind timing/recipients) | alerts/src/kinds.rs:53 | per-kind timing and recipients |
| Auth | session bounds (5–60, 60–1440 min) | identity/src/store.rs:24-25 | wider bounds |
Not existing at all (features, not values): payroll cut-off day, payslip release rules, letter validity, notice
periods, loan eligibility rules, approval reminders, password lockout (Keycloak).

## Acceptance criteria (spec 08 §9, web part) → tests (`web/src/modules/settings/settings.test.tsx`)
- [x] 1 «الويكند» → «أيام الراحة الأسبوعية» first; Enter opens «أسبوع العمل والتقويم» with focus on it:
  `typing «الويكند» shows «أيام الراحة الأسبوعية» first; Enter opens the calendar section on that key` +
  `arriving from search focuses the setting control`.
- [x] 3 hidden cards, no counts: `shows only the sections the server lists, per cluster, …` (USERS / not-listed absent).
- [x] 4 default / changed / last changed + history of this section only: `shows its keys with default, "changed",
  "affects" and the last change`, `the history drawer lists only this section's changes`, `… may not be read`.
- [x] 5 review before → after, security note: `reviews every change before → after, then saves all at once`,
  `security changes say they raise a security alert; Cancel sends nothing`.
- [x] 7 every key has ar/en label, description, search entry: `every key the server returns has an Arabic and English
  label, description and search words (§9 check 7)` (all 22 backend keys in the fixture; SETUP exempt, see W-list).
- [x] 8 keyboard search (`/`, arrows, Enter), Arabic and English; 390 px routes added to `narrow-screens.spec.ts`
  (CI E2E). Accordions/sticky search built; 320 px not separately tested.
- [ ] 2 and 6 are server checks (part A tests).

## Evidence
- Machine limit (< 1 GB free RAM, Owner rule): no Docker, no full suite, no build. Ran locally:
  - `tsc -p web/tsconfig.json --noEmit` → 0 errors.
  - `eslint --max-warnings=0` on every changed web file → clean.
  - `vitest run --maxWorkers=1 src/modules/settings/settings.test.tsx` → 34/34.
  - `… src/lib/myPermissions.test.tsx src/app/routing.test.tsx` (+ settings) → 43/43.
  - `… src/app/App.test.tsx src/modules/leave/leave.test.tsx` → 34/34.
  - `packages/i18n` vitest → 28/28 (plural sets, ar/en parity, Arabic script).
- Not run locally (CI does): full web suite, build + bundle budget, E2E 390 px (new routes listed), real-browser RTL.

## Log
- 2026-12-13 claude-web: claimed (orch brief), card created; branch from PR #379 head b8da7d19 + origin/main merged
  once (notebook conflict in claude-backend.md kept both entries). Built, tests above, card → review.
- 2026-12-13 claude-web: CI run 1: node, e2e (390 px incl. the 10 new routes), contract, isolation green; rust red on
  `permission_matrix: PATCH /v1/tenancy/settings is listed twice` (part A at b8da7d19, backend zone). Part A's newer
  head 94a7b982 already fixes it → merged `origin/task/T-0146-settings-hub` (backend tests only, no web/contract change).
- 2026-12-13 claude-ux (single reviewer + merger, fast lane): reviewed 196f2c9e (web change only; #379 already on
  main). `git merge-tree origin/main HEAD` tree == HEAD tree (dd6fe3db) → no re-merge needed; CI ci-gate green on
  196f2c9e (node, e2e incl. 390 px routes, contract, isolation, rust). Checked: Arabic copy, default / «مُعدَّل» /
  last change / «تؤثر على» per key, before → after review (Cancel focused, security note), read-only per key from
  `can_change`, hub cards/search/recent only from server-listed sections (no hint of hidden ones), old addresses
  (`/admin/*` unchanged, `/settings` and `/admin/settings/<slug>` aliases), combobox/listbox ARIA, RTL arrow order,
  mobile accordions. No blocker. 8 non-blocking → T-0116 u380-1..8. Review file
  `reports/reviews/2026-12-13_2359_claude-ux_PR380_T-0146w.md`. NOT checked: real browser (no build here), screen
  reader, 320 px, mock mode, English copy line by line. Card → done.
