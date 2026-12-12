# T-0145w — Roles & permissions screens (web part of T-0145)

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — built locally (Owner exception #26) · wave 1 of the parity plan |
| Deliverable | Every screen of `ai-workspace/specs/ux/06-roles-permissions.md` against the T-0145 contract |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE |
| Priority | P0 |
| Depends on | T-0145 part A (PR #369, head 1d30f699 — this branch is stacked on it + origin/main 7fc39fb4) |
| Reviewer | claude-ux (area sign-off of web) + claude-qa (fast lane, one round) |
| Branch | task/T-0145w-roles-permissions-screens |
| Created / Started / Done | 2026-12-13 / 2026-12-13 / — |

## Goal
Owner / HR admin can see, build and change roles with a reach per grant, assign roles with a reach, see what any user
can really do and why, and who holds any permission — with no control or state of the spec silently dropped.

## Files / areas locked
- web/src/modules/roles/** (new module; the parent card named `modules/company/**` — a separate module keeps the lazy
  chunk and strings apart; nothing in `company/` changed)
- web/src/app/App.tsx (routes + provider), web/src/app/layout/NavLinks.tsx (menu gating)
- web/src/lib/myPermissions.tsx (new), web/src/lib/permissions.tsx (4 codes)
- web/src/modules/audit/auditModel.ts (access action / entity labels, spec §7)
- packages/i18n/** (`roles` lazy namespace; `common` nav.admin.roles + nav.me.access; `admin` audit labels)
- web/AREA.md, packages/i18n/AREA.md

## What was built (spec section → screen)
| Spec | Route / component | Notes |
|------|-------------------|-------|
| §1 roles list | `/admin/roles` `RolesPage` | default roles first (fixed order) then custom A→Z; type chip, «معدَّل» badge, users-count link to tab 2, module coverage (bars `aria-hidden` + "x من y" text), «كل الوحدات» expands every module, read-only summary line, search by role name AND permission label/code («يتضمّن: …»), type filter, «دور جديد» (manage only, full width on phone), «من يملك…» (role.read + user.read), «مقارنة دورين», banner for unreviewed new codes → first role `?view=new`. Loading / error / denied / no-hit states. Phone: one summary line instead of bars. |
| §2 role page | `/admin/roles/<code>` `RolePage` | header (name ar/en, description, code LTR, type, «معدَّل», users link), ⋮ menu: نسخ الدور / إعادة الافتراضي (default non-owner) / تعديل الاسم والوصف / حذف الدور (custom). Tabs (real tablist, arrows/Home/End, `?tab=` in URL). Owner → read-only + sentence; no manage → read-only + sentence. Not-found / error / loading states. |
| §2.1 tree | `PermissionTree` | disclosure groups (not role=tree), collapsed except groups with grants, search, view all/granted/not granted/new, expand/collapse all, per group «منح الكل ▾» (3 reaches; non-scoped codes get ASSIGNED) and «إزالة الكل», checkbox per code (44 px on touch), reach select ONLY for `scoped=true` (accessible name «المدى: {label}»), otherwise plain text: «على مستوى الشركة» / «لنفسه فقط» / **«حسب التعيين — لا يمكن تضييقه بعد»** + why, ⚠ = shape + sr-only «صلاحية حساسة», sensitive note when ticked, "needs X" note when a required code is missing, ⓘ panel (code LTR, reach rule, requires, sensitive). Sticky save bar (page padding = bar height) + discard. |
| §2.1 save review | `SaveReviewDialog` | affected users (Arabic plurals), + / − / ~ lines, `roles.sensitive.wide` when a sensitive code is added/widened and a holder is assigned ALL, reason (≤ 300), named save button with plural count; sends `expected_version`. Bottom sheet on phone. |
| §2.2 users tab | `RoleUsersTab` | user · assignment reach (entity/unit names) · since · status · ⋮ (صلاحيات المستخدم / تغيير المدى / إزالة الدور). «تعيين مستخدم». Denied users list → sentence, rest of page works. Empty state. |
| §2.3 history | `RoleLogTab` | audit events `entity_type=role&entity_id=<role id>`, kind / date filters, load more, «التفاصيل» expands before/after as the review lines + reason. Tab hidden without `platform.audit.read`. |
| §2.4 danger | `DeleteRoleDialog`, `RestoreDefaultsDialog` | delete with users → count + link to users tab, no delete button; restore names the action. |
| §2.5 compare | `/admin/roles/compare?a=&b=` `ComparePage` | two pickers (URL), only differing rows unless «عرض المتطابق أيضاً», "—" read as «غير ممنوحة». |
| §3 new role | `NewRoleDialog` | name ar/en (required, ≤ 100), description ar + en (≤ 300), start: blank / copy of a role (owner excluded) / template (4, with hint); TAKEN on the field; opens the new role. Also «نسخ الدور» (prefilled). |
| §4 user access | `/admin/users/<membership>/access` + `/me/access` (D4) | roles (reach, since, ⋮ change / remove, «إضافة دور»), effective permissions grouped by module with search + module filter, reach text from the SERVER's `EffectiveScope` kinds, «لماذا؟» = one line per role incl. "no overlap" lines; assignment history. Self view read-only. Denied / not found / error states. |
| §5 assign / change | `AssignRoleDialog` | user (or fixed), role (or fixed), 5 reaches (owner: only «كل الشركة» enabled), entity / unit pickers (fallback to ID box if the list is refused), dry-run preview (debounced, top 5 + «عرض كل الصلاحيات»), change = ONE `PUT` (atomic). |
| §6 who can | `/admin/roles/lookup?code=&employee=` `LookupPage` | permission picker grouped by module, optional employee, holders: user · via role (grant reach) · effective reach · link to access page; count (plurals); CSV export; prompt / empty / denied / error. |
| §7 audit labels | `audit/auditModel.ts` + `admin.json` | 16 access / security actions + `role`, `membership_role`, `permission` record types. |
| menu | `MyPermissionsProvider` + `NavLinks` | the user's OWN effective permissions (allowed for everyone, D4) feed `usePermissions()` app-wide; «الأدوار والصلاحيات» needs `platform.role.read`, company / settings / audit items their read codes; «صلاحياتي» for everyone. Unknown (loading / failure) = shown, server decides. |

Every refusal code of the server has its own sentence (ar + en, test per code): NOT_HELD (lists the codes' labels),
SELF_ESCALATION, STALE_VERSION (+ «تحديث الصفحة», draft dropped), READ_ONLY, copy of owner, NOT_SYSTEM_ROLE,
SYSTEM_ROLE (delete / rename), ROLE_IN_USE, TAKEN, NOT_SCOPED, UNKNOWN_PERMISSION, DUPLICATE, UNKNOWN_ROLE,
copy+template NOT_ALLOWED, ALREADY_ASSIGNED, LAST_OWNER, OWNER_REQUIRES_ALL, TOO_LONG, unknown legal entity / org unit,
bare 403, 404.

## Contract wins — differences from the spec (names / shapes) and missing pieces (no endpoint invented)
| # | Spec | Contract (T-0145 part A) | What the screen does |
|---|------|--------------------------|----------------------|
| C1 | permissions carry `module`, `added_at` | `group`, no `added_at`; `RoleView.new_codes` | tree groups by `group`; «الجديدة» filter + list banner from `new_codes` |
| C2 | «لا (ذاتي)» codes | `scoped=false`, same as company-wide codes | UI list `SELF_ONLY_CODES` (9 codes, test: all exist in the server catalog) → «لنفسه فقط» |
| C3 | 8 people codes «نعم» (scoped) | `scoped=false` (T-0145 decision 1, T-0145b) | no select; «حسب التعيين — لا يمكن تضييقه بعد» + plain reason (works only for a company-wide assignment). `scoped` wins as soon as the server flips it |
| C4 | effective item `reach_text_key`, `people_count` | `scopes: EffectiveScope[]` (9 kinds), no count | kind → sentence (no client computation); no count shown |
| C5 | one description | `description_ar` + `description_en` | both fields |
| C6 | templates by Arabic name | enum READ_ONLY / BRANCH_SUPERVISOR / ATTENDANCE_OFFICER / PAYROLL_MAKER | labels + hints in i18n |
| C7 | holders paged; CSV file | `{code, items}` not paged; CSV as JSON `{file_name, content_type, content}` | one table; Blob download |
| M1 | list row «أنشأه: سارة · 03 ديسمبر» | RoleView has no creator / created date | not shown (gap → backend) |
| M2 | restore shows the diff BEFORE | no "shipped defaults" read | dialog says so; result diff via history |
| M3 | §5 "roles the caller may assign" server list | not built (backend decision 8) | all roles listed; server 403 → «FORBIDDEN» sentence |
| M4 | user names | access API has ids only (identity directory = T-0096) | «مستخدم #XXXXXXXX» / «أنت» |
| M5 | role history incl. assignments | assignment events are `membership_role` by assignment id — no filter by role | role tab: role events + a note; user page: history per CURRENT assignment (removed ones only in the audit log) |
| M6 | user page link "audit log filtered to that membership" | audit API cannot filter by membership | per-assignment history section instead |
| M7 | session permission list | SessionView has none | own effective permissions (D4 endpoint) |

## Decisions (Owner: speed — recorded here)
1. New module `web/src/modules/roles/` + lazy `roles` namespace instead of `modules/company/**` (chunk size, strings).
2. Menu gating app-wide from the caller's own effective permissions; unknown = shown (server decides).
3. «إعادة الافتراضي» offered for every default role except owner (server refuses what it must).
4. Phone: top buttons wrap instead of a «⋯» overflow menu; «دور جديد» full width above the list; dialogs as bottom sheet.
5. Compare stays a 3-column table inside a labelled scroll region on phone (cells are short).
6. Unsaved-changes guard = `beforeunload` only; the home-made router cannot block in-app navigation (backlog).
7. No MSW mock handlers for `/v1/access/*` in this card (`vite --mode mock` shows the error state on these pages) — backlog.

## Acceptance (spec 06 §10) — web side
- [x] 3 no manage → no «دور جديد», checkboxes disabled (test `owner role and users without manage…`, `without platform.role.manage…`)
- [x] 4 NOT_HELD listed in the dialog (test `saves through the review dialog…`)
- [x] 5 SELF_ESCALATION sentence (model test per code)
- [x] 6 STALE_VERSION + refresh (test `a stale version offers a refresh…`)
- [x] 7 delete blocked with count (test `delete: blocked…`)
- [x] 8 union + why names both roles (test `shows roles, the server-computed reach and why`)
- [x] 9 who-can list + export (test `lists the holders…`)
- [x] 10 history before/after (test `history tab…`)
- [x] 11 every code has an Arabic label (test reads `backend/crates/access/src/catalog.rs`: 67 codes) · ar + en
- [ ] 11 390 / 320 px, keyboard only in a real browser — NOT run (1 GB RAM: no browser this session); layout is
      flex-wrap / scroll regions / 44 px targets by construction → claude-ux / claude-qa to check

## Evidence
- Local (1 GB RAM, no Docker / browser / full suite): `tsc -p web/tsconfig.json` ✓ · `eslint --max-warnings=0` on all
  changed web files ✓ · `vitest --maxWorkers=1`: `roles/rolesModel.test.ts` 99 ✓, `roles/roles.test.tsx` 17 ✓,
  `lib/myPermissions.test.tsx` 3 ✓, audit + routing + App + lazyNamespace 43 ✓, `me/me.test.tsx` 14 ✓,
  `packages/i18n` 28 ✓. Full web suite, build + bundle budget: CI only.

## Log
- 2026-12-13 claude-web: card created (sub-card of T-0145), built, to review.
- 2026-12-13 claude-ux (signs for claude-qa, web-only): APPROVE fast lane on 40274490 (main synced, ci-gate green);
  review `reports/reviews/2026-12-13_2330_claude-ux_PR374_T-0145w.md`; backlog ux145-1..3. Merged → main f2596adc. DONE.
