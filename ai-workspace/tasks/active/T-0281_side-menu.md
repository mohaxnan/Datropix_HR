# T-0281 — Side menu to the approved design

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) |
| Deliverable | One side menu for the whole app, as in the approved design; every page stays as it was |
| Role | claude-web |
| Owner | claude-web |
| Status | ACTIVE — built 2026-12-30, waits for review |
| Priority | P1 |
| Size | S |
| Depends on | T-0278 S1 |
| Reviewer | claude-qa; claude-ux for the comparison with the design |
| Branch | task/T-0281-side-menu |
| Created / Started / Done | 2026-12-30 / 2026-12-30 / — |
| Source | Owner's order of 2026-12-30, given by claude-orch: the menu of the approved prototype, everywhere in the app, and only the menu |

## Goal
The menu has the order, names, look and behaviour of the approved design. Nobody loses a page he reached from the old one.

## Scope
- In: the side menu from `md` up, the same menu in the phone drawer, its strings and colours (`nav-*` tokens).
- Out: page contents, buttons, tables, the top bar, the tabs of payroll, the menu of the payroll settings (T-0280).

## Files / areas locked
- web/src/app/layout/**, web/src/modules/tasks/TaskNavBadge.tsx, web/src/styles/globals.css, the tests that read the menu
- packages/design-tokens/** (new `nav-*` colours), packages/i18n/locales/*/common.json (`nav`), web/keycloak-theme/**/tokens.css (generated)
- tests/e2e/specs/narrow-screens.spec.ts (the test that opens the drawer)

## Where each link of the old menu is now
Rights are the same as before for every link (`routePermissions.ts`, not changed). "Same" = same name.

| Old group | Old link | Address | New section | Name there |
|---|---|---|---|---|
| — | اليوم | `/` | الرئيسية (the entry itself) | الرئيسية |
| — | المهام | `/tasks` | الرئيسية | same; the count shows on الرئيسية while its list is folded |
| خدماتي | صفحتي | `/me` | الرئيسية | same |
| خدماتي | قسائم راتبي | `/me/payslips` | الرئيسية | same |
| خدماتي | مخالفاتي | `/me/violations` | الرئيسية | same |
| خدماتي | صلاحياتي | `/me/access` | الرئيسية | same |
| خدماتي | إشعارات البريد | `/me/email` | الرئيسية | same |
| خدماتي | دوامي | `/me/schedule` | الحضور والإجازات | same |
| الموظفون | الموظفون | `/people/employees` | الموظفون | قائمة الموظفين |
| الموظفون | الهيكل التنظيمي، نظرة على الهيكل، مخطط الموظفين، المسميات الوظيفية، التنقلات والتغييرات، وثائق قاربت على الانتهاء، قرارات العقود والتجربة | `/people/org`, `/structure`, `/chart`, `/positions`, `/job-changes`, `/expiring-documents`, `/contract-reviews` | الموظفون | same |
| الموظفون | خطابات الموظفين | `/letters/manage` | الموظفون | same |
| الموظفون | المخالفات والجزاءات | `/discipline/violations` | الموظفون | same |
| الموظفون | العهد، طلبات العهد | `/custody/assets`, `/custody/requests` | الموظفون | same |
| الطلبات | طلباتي، الموافقات، كل الطلبات | `/requests`, `/approvals`, `/all-requests` | الطلبات | same |
| الطلبات | خطاباتي، عهدتي، سلفي | `/letters/mine`, `/custody/mine`, `/loans/mine` | الطلبات | same |
| الإجازات | إجازاتي، تقويم الفريق، أرصدة الإجازات | `/leave/mine`, `/leave/calendar`, `/leave/balances` | الحضور والإجازات | same |
| الحضور والانصراف | الحضور اليومي، قرارات الحضور اليومية، كشف الحضور الشهري، جدول الدوام، البصمات، حضوري، الاستئذان، طلبات العمل الإضافي | `/time/board`, `/issues`, `/sheet`, `/roster`, `/punches`, `/attendance`, `/short-absences`, `/overtime-requests` | الحضور والإجازات | same |
| الرواتب | مسيرات الرواتب | `/payroll/runs` | مسير الرواتب | مسير الرواتب |
| الرواتب | مستحقات نهاية الخدمة | `/eos/settlements` | مسير الرواتب | المخالصة النهائية |
| الرواتب | شهر الرواتب، تصحيحات القسائم، أسماء الإضافات والخصومات، السلف | `/payroll/month`, `/corrections`, `/names`, `/loans/manage` | مسير الرواتب | same |
| — | التقارير | `/reports` | مركز التحليلات (the entry itself) | مركز التحليلات |
| إدارة الشركة | الإعدادات | `/admin/settings` | foot of the menu | same |

An employee without another role: صفحتي (with صلاحياتي، إشعارات البريد) · الطلبات · الموافقات, only when a request waits for him ·
الحضور والإجازات · قسائم راتبي · مخالفاتي · المهام.

## Approved places we have no page for (not shown)
Each is added to `navModel.ts` with its first page, at this place:
- after الموظفون: العلاقات الحكومية
- in مسير الرواتب, after its first page: الامتثال للتأمينات الاجتماعية, مخالصات الإجازات; after المخالصة النهائية: سجل الحوالات
- after مسير الرواتب: المحاسبة, مسار العمل التلقائي; after مركز التحليلات: التطبيقات
- then, under the grey heading المواهب: التوظيف, تخطيط القوى العاملة, الأداء, التفاعل, التعلم والتطوير
- under the heading السفر والمزايا: السفر, التذاكر, المزايا
- in the foot, above الإعدادات: رشّح واربح

The two headings, and the line between their blocks when the menu is collapsed, come with the first page under them.

## Differences from the design that stay
- A section other than payroll has a small arrow that opens its pages without leaving the page: the design has no pages under them, we do.
- The count of tasks: a number on الرئيسية, a red dot when collapsed. The design has no tasks.
- The top bar stays as it was, so the menu starts at the top of the window with the product name; collapsed, the top bar shows the name.
- Below `md` the menu is a drawer, as before, not a strip beside the page.
- The line "مشغل بواسطة" is 12 px (design: 13 px): the type scale has no 13 px outside payroll.
- The tabs above the payroll lists stay. All four are in the menu too, and the design has none: to be decided by claude-orch.

## Acceptance criteria
- [x] Order, names, icons, sizes and the two looks of the current entry as in the design.
- [x] Every old link is reachable for the same people: compared for every right, five sets of rights and an employee.
- [x] Opens and collapses by its button only, moves the page, kept per device, right from the first paint.
- [x] Nothing outside the menu changes but the width of the page.
- [x] Arabic, English, keyboard, screen reader, phone, low window.
- [ ] The Owner accepted it in the demo.

## Evidence (filled by owner before moving to review/)
See the daily report `reports/daily/2026-12-30_claude-web_T-0281.md`.

## Review rows (claude-qa, #981, approved at 9c1bfd88)
| Row | What | State |
|---|---|---|
| q981-1 | In a window lower than 26rem the current page is not brought into sight on arrival: there the whole menu scrolls, not the list | backlog |
| q981-2 | The reader's own loan (`/loans`, a loan, its consent page) marked payroll, not his requests | done 2026-12-30. Somebody who also manages loans sees payroll marked until the page knows whose loan it is |
| q981-3 | Two checks in `myPermissions.test.tsx` looked for names the menu no longer has | done 2026-12-30 |
| q981-4 | The tests check the names and order of the entries and of payroll only, not of the other lists | backlog |
| q981-5 | Collapsed, the icon said "page" also when it leads to another page of the section | done 2026-12-30 |
| q981-6 | The phone drawer opens with the focus on the first arrow, past its link; the arrow's touch area covers 3 px of the task count | backlog |

## Log
- 2026-12-30 claude-web: main with #978 and #979 taken in; q981-2, q981-3, q981-5 done.
- 2026-12-30 claude-web: built from the menu parts of a7371ea71, without the restyling that came with them.
