# T-0144w — Shifts & roster screens: work patterns, roster draft → publish, special cases, my schedule

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (Owner exception #26) · wave 1 of the parity plan |
| Parent | T-0144 (part B of the card; part A = backend, contract commit 10272b5a) |
| Deliverable | Every screen of spec `ai-workspace/specs/ux/07-shifts-roster.md` §1–§7 on the T-0144 contract |
| Role / Owner | claude-web |
| Status | DONE |
| Priority | P0 |
| Reviewer | claude-ux (area sign-off) + claude-qa (fast lane) |
| Branch | task/T-0144w-shifts-roster-screens (on 10272b5a + origin/main 71381a29) |
| Created / Started / Done | 2026-12-13 / 2026-12-13 / 2026-12-13 |

## Files / areas locked
web/src/modules/time/** · web/src/modules/me/** (MySchedulePage + home card + path) · web/src/app/App.tsx (6 route
lines) · web/src/app/layout/NavLinks.tsx (4 nav items) · web/src/lib/permissions.tsx (5 codes) · web/src/mocks/
(scheduleHandlers + 1 line in mockApiClient + a nullable-totals fix in reportsHandlers) · packages/i18n/** (new lazy
namespace `schedule`, nav labels, `time:day.exempt`, dead `time:shifts.*` strings pruned) · packages/design-tokens/**
(`shift-1`…`shift-8`) · web/keycloak-theme/…/tokens.css (regenerated, committed build output).

## What was built
| Spec | Screen / piece | File |
|------|----------------|------|
| §1 | Work patterns list at `/admin/time` and `/admin/time/patterns`: search, kind + status filters, colour square + name (never colour alone), kind, one-line hours summary, «الافتراضي», people today, warning count; [+ نمط جديد] menu (ثابت / مفتوح / نسخ نمط قائم); row ⋮ تعديل · نسخ · تعيين كافتراضي (confirm) · إيقاف (confirm; 409 IN_USE → its sentence + link to the roster filtered by the pattern; DEFAULT_PATTERN sentence) · تفعيل. States: skeleton, empty (+ menu), empty-filtered, error, denied. Phone: same list stacks as cards. Tab «سجل التعيينات» keeps the legacy T-0120 assignment list (add / remove) working | `PatternsPage.tsx`, `AssignmentLog.tsx` |
| §2 | Pattern editor `/admin/time/patterns/new?kind=FIXED\|OPEN[&copy=<id>]` and `/admin/time/patterns/<id>`: 5 sections (side anchors ≥ 1024 px, accordion `<details>` everywhere); names, 8 colours, kind (radio on new, read-only + reason on edit), note, default-from-tomorrow. FIXED day grid: per weekday on/off, 1–3 periods, «ينتهي في اليوم التالي» chip, unpaid break per period, day total, week total, «نفس أوقات الأحد» + [تخصيص] / «اتباع أوقات …», «نسخ أوقات الأحد إلى كل أيام العمل». OPEN: daily / weekly, required hours, days, earliest / latest punch. Grace: late and early-leave separate, late counting rule, 3 punch windows, missing check-out rule, money note. Overtime: mode, minimum, needs approved assignment (+ text when off), rest-day rule read-only with Art. 107, daily cap (≤ 10 h), pay note. Ramadan: toggle + own grid prefilled 6 h + help. Live labour-law notices (same codes as the server, each with its article, `role=status`, never blocking); server warnings shown after save. Edit of a used pattern → «تطبيق التعديل» dialog with the date (≥ tomorrow). Unsaved-changes guard (Cancel, back link, browser leave). Sticky save bar | `PatternEditorPage.tsx`, `scheduleModel.ts` |
| §3 | Roster `/time/roster`: prev / next / today, week · 2 weeks · month, range in Gregorian + Hijri, filters entity / unit / pattern / search (remembered in localStorage, safe fallback; `?pattern=` from the list), «إظهار المسودة» (only with `time.roster.assign`). Desktop grid `role=grid`: arrows follow RTL (← = next day), Home/End, Enter = cell menu, Space = select, Shift+arrow / Shift+click extends, row checkbox, column header selects the day; every cell named "{employee}، {day date}: {value}[، وفي المسودة: …]". Cells: pattern + colour, ◆ مؤقت, مفتوح N س, راحة, عطلة رسمية, إجازة, معفى, بلا دوام, رمضان tag; past days shaded. **Draft = dashed box with the word «مسودة» + its value, under the published value — never alone, never colour only**; legend says so. Cell menu: published value + times + note, draft, past-day sentence, تعيين دوام… · جعله يوم راحة · إزالة التغيير (confirm) · إرجاع إلى مسودة (confirm) · عرض الحضور. Bulk bar «تعيين دوام للمحدد (n)». Sticky draft bar: count + people + range, [مراجعة ونشر], [تجاهل المسودة] (confirm). ⋮ export CSV / print (print title, swatches hidden). Load more (cursor 50). States: skeleton, empty filter, no patterns (+ link), error, denied. Phone < 768 px: «عرض اليوم» (7-day strip ◂ ▸ + everyone that day) / «عرض الموظف» (one person's days), «تحديد» mode with checkboxes, sticky draft bar | `RosterPage.tsx` |
| §4 | Assign dialog: لمن (selected n / org unit — unit = standing only), standing / temporary / open with their help, pattern list filtered by kind, «أوقات مخصّصة…» (temporary, needs `time.shift.manage`, 1–3 periods), «جعل هذه الأيام أيام راحة», from / to (rules per kind, ≤ 366 days), weekday subset, note, reason when the start is before today (only with `time.roster.change_past`), «سيبقى التغيير مسودة حتى يُنشر», [إضافة إلى المسودة] / [إضافة ونشر مباشرة] (opens §5). 409 overlap → one line per person + dates, «استبدال المتداخل» / «إلغاء» | `AssignDialog.tsx` |
| §5 | Review & publish: preview, "n تغييرات، m موظفين", warnings with person, date and the legal reason ("التحذيرات لا تمنع النشر"), each change (who, range, value, days, note, past reason), notify checkbox (default on), «نشر n تغييرات»; result "نُشر … أُشعر …"; empty preview says so | `PublishDialog.tsx` |
| §6 | Special cases `/admin/time/special-cases`: employee filter, rows with two chips (yes/no in words), dates, reason; add / edit / delete; at least one flag; reason list + text (required for «أخرى»), PDPL help text; link to settings for Ramadan dates; empty state; phone = cards | `SpecialCasesPage.tsx` |
| §7 | `/me/schedule`: today card (pattern, times, grace + punch-from time), next 14 days / this month, temporary ◆ + note, open "8 ساعات خلال اليوم", rest, holiday, leave, exempt, Ramadan; empty, not-linked, error. Home card «دوامي» (today + 2 days) on `/me`; hidden on 403 / 404 | `me/MySchedulePage.tsx`, `me/MyHomePage.tsx` |
| §6/§8 | Attendance day of an exempt employee reads «معفى من البصمة» (DayStatusBadge) | `timeUi.tsx` |
| — | Nav: «جدول الدوام», «أنماط الدوام» (was «الورديات»), «حالات خاصة», «دوامي» (both menus) | `NavLinks.tsx` |

Refusal codes with their own Arabic sentence (`schedule:error.*`): IN_USE, DEFAULT_PATTERN, KIND_FIXED,
EARLIER_THAN_PENDING_CHANGE, PAST_DATE, PAYROLL_LOCKED, PUBLISHED, NOT_LINKED (+ OVERLAP as the per-person line).

## Contract vs spec — differences (the contract wins; nothing invented)
1. Spec extends `/v1/time/shifts`; contract has new `/v1/time/patterns` (GET list `include_inactive`, POST, GET, **PUT** whole pattern with `apply_from`, `deactivate`, **`activate`**). Legacy `/v1/time/shifts` is no longer used by the web; `/v1/time/shift-assignments` is (assignment log tab).
2. «تعيين كافتراضي» has no endpoint of its own → PUT of the whole pattern with `is_default: true`, `apply_from` = tomorrow.
3. «تجاهل المسودة»: spec had no endpoint; contract `POST /v1/time/roster/discard` is used.
4. Refusals: PAST_DATE = 403 with detail `from` PAST_DATE; PAYROLL_LOCKED = 409 with detail `from`; OVERLAP = 409 CONFLICT, one detail per person `field = employee id`, `code = OVERLAP_<yyyymmdd>_<yyyymmdd>` (parsed for the dialog line).
5. IN_USE "with counts": contract says details field `people_count`; the web reads the number from that detail's `code` and falls back to the list's `people_count` — **backend please confirm the shape** (w144w-1).
6. Warning codes: contract has `RAMADAN_OVER_6` and `RAMADAN_WEEKLY_OVER_36` → two sentences (`patterns.warn.ramadan_daily` / `_weekly`) instead of the spec's one `patterns.warn.ramadan`.
7. Publish warnings carry a date, not a weekday → the weekday in the sentence comes from the date.
8. Export returns JSON `{file_name, content, …}` (not a raw CSV) → the browser saves `content`.
9. `check_in_closes_after` is nullable (= no limit, patterns from before T-0144) → the field is optional; empty sends null.
10. `ScheduleDay` has `leave_type_code` only (no name) → cells say «إجازة».
11. `RosterDraft` has no date range → «إزالة التغيير» warns that the whole draft change goes.
12. `EmployeeRule` has no employee name → names from the employee directory (first 200, known w118-2).
13. `/v1/me/schedule` 404 when not linked → treated as NOT_FOUND or NOT_LINKED.
14. i18n: the card said `web/src/i18n/**` keys `patterns.* roster.* …`; strings live in `packages/i18n` — new lazy namespace **`schedule`** (the spec's `assign.*` keys collide with the legacy `time:assign.*`). Spec ICU plurals → i18next plural keys (ar six forms, en two).

## Not built here (listed, not dropped)
- w144w-2 Attendance screens do not yet show the new optional day / total fields (`short_minutes`, `overtime_minutes`, «إضافي غير معتمد», `over_cap_minutes`, `exempt_days`) — only the exempt badge is done. Next web card.
- w144w-3 Correction dialog does not show the day's resolved periods (§8): `AttendanceDay` has only `shift_id`.
- w144w-4 Assign dialog is not opened from the employee profile yet (people module) — roster cell and bulk only.
- w144w-5 Settings `work.ramadan_ranges` and `time.notify_on_publish` UI = spec 08 / settings screen; here only a link.
- w144w-6 Labels of the 5 new permission codes in the roles screens (T-0145 roles namespace).
- w144w-7 Column headers show the Gregorian day number (full Gregorian + Hijri date in the cell names, header title and the range line); Shift+click toggles single cells (no rectangle range); print has no `@page` A4-landscape rule; phone cell menu is a dialog pinned to the bottom, not a swipe sheet.
- Overtime pay / requests = T-0149 / T-0150.

## Decisions taken (defaults, Owner rule "decide and record")
- `/admin/time` shows the work patterns (spec: "replaces the «الدوامات» tab"); the old shift dialog and its form code are removed; the old assignments list stays as tab «سجل التعيينات».
- Phone layout below 768 px (`md`), chosen with `matchMedia` (one tree rendered, not both).
- Unsaved guard: Cancel + back link + `beforeunload`; other nav links are not intercepted.
- New design tokens `shift-1…8` (light deep / dark soft, each ≥ 3:1 on cards, test added).
- Demo mode (`vite --mode mock`) gets `mocks/scheduleHandlers.ts` with synthetic data.

## Acceptance criteria (web side of spec §11)
- [x] 4 draft never looks published / never in my schedule — `schedule.test.tsx` "marks a draft in words…", "shows today … and never a draft"
- [x] 5 refusals shown with their sentence — "says in Arabic why a change in a locked payroll month is refused"
- [x] 6 13-hour span: warning while typing + saved + server warning — "warns about a 13-hour span…"
- [x] 7 exempt shows «معفى» — roster cell kind test + "Attendance day of an exempt employee"
- [x] 11 grid keyboard (arrows follow RTL), phone day / employee lists, Arabic + English — "…moves with arrows in RTL…", "Roster (phone, 390 px)"
- [ ] 1–3, 8–10: backend computation / isolation (part A)

## Evidence
- `node node_modules/typescript/bin/tsc -p web/tsconfig.json --noEmit` → 0 errors.
- `npx eslint --max-warnings=0 src` (web) → 0 problems.
- `npx vitest run --maxWorkers=1` per file: `scheduleModel.test.ts` 20/20, `schedule.test.tsx` 18/18, `time.test.tsx` 10/10 (+ `timeModel.test.ts`), `me.test.tsx` 20/20, `app/App.test.tsx` + `app/lazyNamespace.test.tsx` 21/21; `packages/i18n` 29/29; `packages/design-tokens` 25/25; `node web/scripts/build-keycloak-theme.js --check` → up to date.
- Not run locally (memory): full web suite, `vite build` + bundle budget, Playwright — CI runs them.

## Log
- 2026-12-13 claude-web: sub-card created from T-0144 part B, built on contract 10272b5a + main 71381a29; moved to review.
- 2026-12-13 claude-qa: reviewed together with T-0144 in PR #377 (head 57e24fd5): APPROVE fast lane, findings q377-1..12 in T-0116 (web: q377-8, q377-9); merged to main.
