# AREA — `web/` (the browser app)

Owner: **claude-web** · Second reviewer: **claude-ux** (ai-workspace/team/OWNERSHIP.md). Change map per ADR-0014 §2.
Setup and commands: [README.md](README.md).

## 1. Purpose
The React + Vite + TypeScript app every user sees: Arabic RTL first, English LTR second. It only shows and collects
data; every rule lives in the API. It reaches the API only through the generated client (`packages/api-client`).

## 2. Entry points / public interface
| Path | What it is | Who relies on it |
|------|-----------|------------------|
| `index.html` → `src/main.tsx` | boot: creates i18n + the API client, renders `<AppProviders><App/></AppProviders>` | the browser |
| `src/app/providers.tsx` | `AppProviders({ i18n, apiClient })`: i18n, Radix direction, Motion (reduced motion), `AppErrorBoundary`, `ApiClientProvider` | every test that renders the app |
| `src/app/App.tsx` | `ROUTES` path → page (each page a `lazy()` chunk), `routeFor` (unknown path → NotFoundPage), `LoadingState` as the chunk fallback | routing tests |
| `src/app/router.tsx` | minimal History-API router (T-0096): `usePathname`, `navigate(path, { replace })`, `Link`, `isCurrentPath` — no router dependency | App, NavLinks, pages |
| `src/app/i18n.ts` | `createI18n()`, `LOCALE_STORAGE_KEY` (`datropix.locale`), keeps `<html lang dir>` in step | tests, LanguageSwitcher |
| `src/app/layout/` | AppShell, SideNav (inline-start), MobileNav drawer (today's date below `sm`, T-0060), NavLinks, TopBar (TodayDate from `sm` + ApiStatus + LanguageSwitcher) | every page |
| `src/components/ui/` | shadcn primitives adapted to tokens + logical CSS; `dialog.tsx` (centered `DialogContent`, inline-end `DrawerContent`), `field.tsx` (`Field`, `Input`, `Select`, `InlineMessage`) (T-0096) | all components |
| `src/components/states/` | `LoadingState`, `EmptyState`, `ErrorState`, `DeniedState`, `StaleNotice`, `errorMessage` (T-0038); `ApiFailureState` (403 → denied, else error) + `SaveFailureMessage` (T-0096) | every future screen |
| `src/components/attachments/` | `Attachments` (T-0111 F2): the one attachment control of every record, lazy; use and rules in README "Attachments" | modules that attach files (first: payroll entry, F3) |
| `src/components/common/` | `LanguageSwitcher`, `ApiStatus`, `TodayDate` (today in Hijri + Gregorian, T-0050; `placement` `topbar` from `sm` / `menu` below `sm`, T-0060) | TopBar, MobileNav |
| `src/lib/api.tsx` | `createWebApiClient`, `ApiClientProvider`, `useApiClient()` — the ONLY way to call the API | every future screen |
| `src/lib/apiHealth.ts` | `checkApiHealth`, `useApiHealth` (`/health`, T-0026) | ApiStatus |
| `src/lib/apiResult.ts` | `callApi` (folds HTTP + network failures into `ApiFailure`: unauthenticated / denied / error), `useApiLoad` (loading → ready / failed, reload) (T-0096) | every screen that loads data |
| `src/lib/myPermissions.tsx` | `MyPermissionsProvider` (around the shell): the caller's own effective permissions → `usePermissions()`; nav items with `requires` hide when a code is KNOWN missing (T-0145w) | shell |
| `src/lib/permissions.tsx` | `PermissionsProvider`, `usePermissions().can(code)`, `PERMISSION` codes; unknown = allowed, server decides (UI hiding is convenience only) (T-0096) | admin screens |
| `src/lib/useIsWide.ts` | `useIsWide()` — wide layout from 768 px by media query (T-0180) | payroll run table, tasks |
| `src/modules/approvals/allRequests.ts` | Filters of `/all-requests` (address, server question), whom a request waits for, the way back from a request (T-0206) | the list of all requests, request page |
| `src/modules/approvals/requestFacts.ts` | `readFacts(type, facts)`: label and format per fact of the built-in request types; unknown facts are counted, never printed (T-0184) | request page, inbox, decision dialog, payroll approval card |
| `src/modules/leave/leaveTypesModel.ts` | Leave types settings (T-0248 S3): the law and company lists, `belowFloor` (mirror of backend `law::below_floor`, refusal shown with the law value), the company type form (`co_` code from the English name) and its audience (null = every active employee); screens `LeaveTypesPage.tsx` (tab «أنواع الإجازات» of `/admin/leave`), `LeaveTypeDialogs.tsx`, `LeaveAudienceFields.tsx` (the request designer's audience rules and words); mock `mocks/leaveHandlers.ts` (`withCompanyType`) | leave types page, sick paper question |
| `src/modules/leave/requestWindowModel.ts` | Leave request date window (T-0254 S1, mirror of backend `leave::window`): the type's own value replaces the company's (null = company, -1 = no limit), `startWindowOf` (the caller's own dates from `requestable_types`, for HR worked out with `useCompanyWindow`), `windowMiss`, the reason rules (≤500), the type form's company / none / days rule; settings rows `REQUEST_WINDOW_KEYS` in `settings/settingsModel.ts` | request form, leave type form, leave settings |
| `src/lib/date.ts` | `useDateFormatters()` over `@datropix/date-utils` + the user's display settings; `useTodayCivilDate()` (Saudi time, turns over at midnight) | any screen that shows a date |
| `src/modules/<module>/` | one folder per product module: `tasks` (T-0148 W1: `/tasks` list with 3 tabs, URL filters, bulk, board with «نقل إلى» menu + native drag, task drawer / `/tasks/:id` with proof box, 4 people, checklist, comments with @mention, timeline; `NewTaskDialog` with repeat; shell `TaskNavBadge`; Today `TasksCard`; mock `mocks/tasksHandlers.ts`), `time` (its `sheet/` folder is the monthly attendance sheet `/time/sheet`: items, confirming, reopening, files, later differences, and the employee's own month on the calendar page, T-0149; mock `mocks/sheetHandlers.ts`; `/time/short-absences` hours away inside a work day, T-0207: rules in `shortAbsenceModel.ts`, mock `mocks/shortAbsenceHandlers.ts`; `/time/overtime-requests` overtime of one day asked before or after it, T-0207 slice 2: rules in `overtimeRequestModel.ts`, the sheet's offer in `sheet/sheetModel.ts` (`offeredOf`, `differenceProposal`), mock `mocks/overtimeRequestHandlers.ts`; its `policies/` folder is `/admin/time/policies` (T-0237): overtime, excuse and punch-correction policies in order (the first one that covers an employee wins), their forms, the time-off validity setting; rules in `policyModel.ts` (also read by the overtime request and correction forms), mock `mocks/timePoliciesHandlers.ts`; its `punchPlaces/` folder is `/admin/time/punch-places` (T-0242): fences, place policies, location groups, the phone binding mode tab, and the HR punch facts shared by `/time/punches` and the daily board (`PunchFacts.tsx`, `punchFactsModel.ts`: verdict, place by name, distance, flags; a position only on demand with `time.punch_position.read`, never in a list); the employee file's attendance tab (`people/file/attendance*`) shows the place policy and the punch phones with release; mock `mocks/punchPlacesHandlers.ts`), `home` (+ NotFoundPage), `people` (T-0117; `/people/org` org chart with the head of each unit and the list of units without one, T-0171; its `file/` folder is the fuller employee file, T-0200: first page (`FirstPage.tsx`, T-0210), work contact, private parts that load only when opened, qualifications; mock `mocks/employeeFileHandlers.ts`; its `drafts/` folder holds people entered in steps and finished later, `/people/employee-drafts` (T-0210; model `draftModel.ts`, mock `mocks/draftHandlers.ts`); its `job/` folder holds the changes from a date: job tab, history, `/people/job-changes`, `/people/work-locations`; mock `mocks/jobChangeHandlers.ts`; its `groups/` folder is `/people/groups` + `/people/groups/<id|new>`, employee groups by rule sets or by names with a live preview of who is in and why (T-0172; rules in `groupModel.ts`, keyed by the contract field paths; mock `mocks/groupsHandlers.ts`, joined to the approvals mock by `linkGroupsToApprovals`; the request designer picks groups in `AudienceTab`); its `catalogues/` folder is the company's own business units and grade ladder (T-0249 S1): `/people/business-units` and `/people/grades` (writes only for a company-wide writer, switch-off dialog counts the waiting dated changes that name the value), `useCatalogues` for the job-change dialog, the new-employee form, the structure assignment and the list's columns and filters; rules in `cataloguesModel.ts`, mock `mocks/catalogueHandlers.ts`; its `fields/` folder is the company's own employee fields (T-0238): `/people/fields` settings page, the file tab «بيانات إضافية» (`EmployeeFieldsTab`), the list's field columns and condition builder (`FieldConditions`); every rule in `fieldsModel.ts`, mock `mocks/customFieldsMock.ts`), `company` (`/admin/company`), `settings` (T-0146w: `/admin/settings` hub — clusters, synonym search, setup checklist; `/admin/settings/<slug>` key sections with review + history, `pay-components` GOSI and `eos` rules views, aliases redirect; catalog in `settingsSections.ts`, search in `settingsSearch.ts`), `audit` (`/admin/audit`) (T-0096), `auth` (T-0095: `SessionProvider` + CSRF/401 client middleware, `RequireSession` guard, `/auth/login`, `/auth/callback`, `/auth/choose-company`, `/auth/signed-out`, `AccountMenu` in TopBar; T-0093 part 3: `/invite/accept` (`AcceptInvitePage`, outside `/auth/` and without a session: strips the token from the address bar, `POST /v1/auth/invite`, one generic sentence for every refused link)), `payroll/sending/` (T-0229: who stops a run from being sent, splitting an entry, consents, court decisions; mock `mocks/sendingStopsMock.ts`), `payroll/payments/` (T-0150: `/payroll/runs/<id>/payments` who was paid, receipts, and an unpaid salary with the next one: `CarryDialogs.tsx`, `CarriedSalaries.tsx` on the run page and the approver card, block under the net in `paymentsUi`; mock `mocks/paymentsMock.ts`), `payroll/waiting/` (T-0231: money that waits — `/payroll/open-differences` attendance differences no locked salary settled, `/payroll/open-payments` salaries not paid yet, the block on the month page and the two lines on the payroll page; rules in `waitingModel.ts`, mock in `payrollMonthHandlers.ts` (`db.openDifferences`) and `paymentsMock.ts` (`openSalariesOf`)), `eos` (T-0122w: `/eos/settlements`, `/eos/new` calculator, `/eos/settlements/<id>` printable A4 settlement), `loans` (T-0122w: `/loans/mine`, `/loans/manage`, `/loans/<id>` schedule + early settlement), `custody` (T-0124w: `/custody/assets` catalog + assign/return/retire, `/custody/mine` with receipt, objection and requests, `/custody/requests`, `/custody/assignments`, `/custody/types`, `/custody/assets/<id>` (T-0154 W2b), `/custody/damage-cases` + `/<id>` damage and loss, one page for HR and the employee (T-0154 W3; rules in `damageModel.ts`, mock `mocks/custodyDamageMock.ts`), employee custody tab with transfer, correction and papers (T-0154 W2a), EOS clearance warning), `discipline` (T-0124w: `/discipline/violations` + `/<id>`, `/discipline/table` violations and penalties table, employee violations tab), `letters` (T-0123w: `/letters/mine` request + status + PDF, `/letters/manage` HR list + revoke, `/admin/letter-templates` AR/EN template editor, PUBLIC `/verify` + `/verify/<code>` — no session, no shell), `roles` (T-0145w: `/admin/roles` list, `/admin/roles/<code>` permission tree + users + history, `/admin/roles/compare`, `/admin/roles/lookup` who-can, `/admin/users/<membership>/access`, `/me/access`; its `users/` folder is `/admin/users` (T-0093 part 3): users with roles and status, deactivate / reactivate, invitations with invite / resend / revoke; only roles the reader may hand out over the whole company are offered, never owner; rules in `usersModel.ts`, mock `mocks/usersHandlers.ts` (also `POST /v1/auth/invite`)) | — |
| `lint-rules/` | ESLint plugin `datropix` (`logical-properties-only`, `no-hardcoded-design-values`) + Stylelint config | `npm run lint` |
| `scripts/check-built-css.js`, `scripts/check-bundle-budget.js` | build guards (no physical CSS shipped; JS chunk ≤ 500 kB, entry ≤ 180 kB, start-up JS ≤ 545 kB, no MSW in production) | `npm run build` |
| `vite.config.ts` | `@` alias, dev/preview proxy of `/health` + `/v1` to `WEB_API_PROXY_TARGET`, `vendor-react` chunk (T-0134) | developers |

## 3. Invariants (must never break)
| # | Invariant | Guarded by |
|---|-----------|-----------|
| W1 | Logical CSS only (no `ml/pl/left/right/text-left/border-l…`, no `marginLeft` keys, `translate-x` only as an `rtl:`/`ltr:` pair) | `lint-rules/rules.test.js` → `ruleTester.run('logical-properties-only', …)`; `lint-rules/stylelint-config.test.js` → `catches %s`; build step `scripts/check-built-css.js` |
| W2 | Tokens only: no color literals, no arbitrary values, no Tailwind default palette | `lint-rules/rules.test.js` → `ruleTester.run('no-hardcoded-design-values', …)`; `stylelint-config.test.js` |
| W3 | Arabic is the default and RTL; direction always follows the language | `src/app/App.test.tsx` → `renders Arabic RTL by default (page chunk is lazy-loaded)`, `ignores an unsupported stored locale and falls back to Arabic`, `toggles to English LTR and persists the choice` |
| W4 | Every user-visible string comes from `packages/i18n` in ar + en | `packages/i18n/test/i18n.test.ts` → `namespace "%s" has identical keys in ar and en`; hard-coded JSX text = **manual check** (review) |
| W5 | API calls only through the generated client (`useApiClient()`), never a hand-written `fetch` | `src/components/common/ApiStatus.test.tsx` → `calls GET /health through the generated client`; `fetch(` in `src/` = **manual check** (review) |
| W6 | Every screen has loading / empty / error / denied (+ stale) states, using `src/components/states/` | `src/components/states/states.test.tsx` (components); use on each screen = **manual check** (QUALITY.md §E) |
| W7 | The server's English error `message` is never shown; every `ErrorCode` has ar + en text | `states.test.tsx` → `%s has a message in ar and en`, `falls back to the generic message for an unknown code, …` |
| W8 | Accessibility: visible label inside the accessible name, focus ring ≥ 3:1, keyboard operable, drawer for small screens | `App.test.tsx` → `accessible name contains the visible label (WCAG 2.5.3): "اللغة: العربية"`, `keyboard: the highlighted item gets a ring, not only a faint tint; Escape closes`, `has a menu button for small screens / 200% zoom, wired with aria-expanded + aria-controls` |
| W9 | No JS chunk > 500 kB; entry (shell) chunk ≤ 180 kB; start-up JS (entry + modulepreloads) ≤ 545 kB; no MSW/mock code in the production build (T-0134: measured + ~10 %) | build step `scripts/check-bundle-budget.js` |
| W12 | A module's strings load with its lazy chunk and render translated on first paint (ar + en) | `src/app/lazyNamespace.test.tsx` → `renders translated text in %s on the first render after the chunk loads` |
| W10 | No personal data, no company-specific values, no secrets in code or fixtures (CONSTRAINTS rules 30–31) | **manual check** |
| W11 | A crash shows a translated message, never a blank page | `src/app/AppErrorBoundary.test.tsx` → `shows an Arabic message instead of a blank page, and reloads on request` |

## 4. How to change things safely
- **Add a page:** folder in `src/modules/<module>/`, `lazy()` import in `App.tsx`, nav entry in `layout/NavLinks`,
  strings in the module's LAZY namespace (`packages/i18n/AREA.md` §4; only nav labels in `common`), all states from
  `src/components/states/`. Never import a module file from the shell (`app/`, `layout/`, `components/`) — anything
  the shell imports lands in the start-up JS. Run test + lint + build (bundle budget).
- **Call a new endpoint:** the contract changes first (claude-backend, `contracts/openapi.yaml`), regenerate
  `packages/api-client`, then call it via `useApiClient()`; test with `createStubApiClient` (`src/test/apiStub.ts`) —
  a real client with a stubbed network layer, never a mock of the client.
- **Add a string:** add the same key to `packages/i18n/locales/ar/<ns>.json` and `en/<ns>.json` (`common` shell, `admin` company admin, `auth` sign-in) (the i18n test fails
  if they differ); Arabic copy reviewed by claude-ux.
- **Add a shadcn component:** copy from shadcn new-york, replace `pl/pr/left/right` with `ps/pe/start/end`, radius with
  `rounded-input`/`rounded-card`, colors with semantic tokens; lint must pass with no disables.
- **Add a lint rule or close a lint gap:** write the bad case as a fixture test first (`lint-rules/rules.test.js` or
  `stylelint-config.test.js`), then the rule.
- **Show a date:** `useDateFormatters()` only — never `toLocaleDateString` directly (calendar, digits and time zone
  come from settings; see `packages/date-utils/AREA.md`).

## 5. Guarding tests
| Test file | Run |
|-----------|-----|
| `src/app/App.test.tsx` (shell, language, direction, nav, drawer, API status) | `npm test -w @datropix/web` |
| `src/app/AppErrorBoundary.test.tsx` | same |
| `src/components/states/states.test.tsx` | same |
| `src/components/common/ApiStatus.test.tsx` | same |
| `src/components/attachments/*.test.ts(x)` (checks, queue, retry without a second registration, polling, focus, ar/en) | same |
| `src/lib/date.test.tsx` | same |
| `src/components/common/TodayDate.test.tsx` (shell date: both calendars, language, Saudi time, midnight; mobile-menu placement same text + sr label) | same |
| `tests/e2e/specs/locale-and-dates.spec.ts` (owner claude-qa; G4 in a real browser; 375px phone + 700px tablet date placement, T-0060) | `npm --prefix tests/e2e test` |
| `lint-rules/rules.test.js` (ESLint RuleTester), `lint-rules/stylelint-config.test.js` | same |
| `scripts/check-built-css.js`, `scripts/check-bundle-budget.js` | `npm run build -w @datropix/web` |
| ESLint + Stylelint over the app | `npm run lint -w @datropix/web` |

## 6. Dependents
- **Users** (every screen). **claude-ux** reviews copy, flows and accessibility.
- **CI** runs lint, typecheck, test and build for every npm workspace, web included (.github/workflows/ci.yml, `node` job).
- Depends on: `packages/i18n`, `packages/design-tokens` (generated `tokens.css`), `packages/date-utils`,
  `packages/api-client` (generated from the contract — owned by claude-backend). A contract change can break the
  typecheck here; that is intended.
