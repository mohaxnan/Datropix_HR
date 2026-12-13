# T-0147w — Request designer, web (part B of T-0147)

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — built locally (Owner exception #26) · wave 1 of the parity plan |
| Deliverable | Request types list, type designer (6 tabs), publish review, employee request picker + generated form, answers on the request detail (spec `ai-workspace/specs/ux/10-request-designer.md`) |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE — ci-gate green on 679dc2e9 (merged with PR #383) |
| Priority | P0 (Owner request 2026-12-12) |
| Depends on | T-0147 part A (contract-first commit 99b6f229 on `task/T-0147-request-designer`; backend still building there) |
| Reviewer | claude-qa (fast lane) + claude-ux (area sign-off of web) |
| Branch | task/T-0147w-request-designer-web (worktree `.claude/worktrees/web-t0147`), PR base `task/T-0147-request-designer` |
| Created / Started / Done | 2026-12-13 / 2026-12-13 / 2026-12-13 |

## Goal
HR builds company request types without a developer (form fields with versions, who may submit, approval paths
that read the answers, notifications after approval) and employees find and fill them on any device; approvers
read the answers in their language.

## Files / areas locked (all inside claude-web's zone)
- web/src/modules/approvals/** (new `designer/` folder, `NewRequestPage`, `RequestFormPage`; `RequestTypeChainsPage.tsx` removed — its table lives in the designer's paths tab)
- web/src/mocks/approvalsHandlers.ts + new web/src/mocks/requestDesignerMock.ts (contract-shaped mock engine)
- web/src/modules/leave/leave.test.tsx (one test followed the removed "New request" dialog)
- packages/i18n/locales/{ar,en}/approvals.json (`rd.*`, `timeout.AUTO_APPROVE`)
- tests/e2e/specs/narrow-screens.spec.ts (7 new routes at 390 px)

## What was built
| Spec | Screen / piece | Where |
|------|----------------|-------|
| §1 | `/admin/request-types`: search (Arabic letter forms folded), filters source / status (default «الكل عدا الموقوف») / category; table (cards below 640 px); row ⋮ open · copy · stop / reactivate · preview as employee · delete never-published draft; empty-custom state with [+ نوع طلب جديد] | `RequestTypesPage.tsx` |
| §2 | New type dialog: names ar/en, category, start = empty / copy of a type / template (4 starters), description ar/en → DRAFT, opens the designer on «النموذج» | `designer/NewTypeDialog.tsx` |
| §3 | Designer `/admin/request-types/<id>?tab=`: header (status, «الإصدار n», preview, [نشر] / [نشر التعديلات], ⋮), unpublished-changes bar ([مراجعة ونشر] / [تجاهل التعديلات]), stopped note, 6 ARIA tabs (arrow keys, Home/End, deep links), unsaved-tab marker | `designer/RequestTypeDesigner.tsx` |
| §3.1 | «عام»: names, category, descriptions, submit mode, limit (none / one open / every N days), requester may cancel, reference prefix with live example | `designer/GeneralTab.tsx` |
| §3.2 | «النموذج»: ordered fields, 10 field types, ⓒ badge, conditional badge; field editor drawer (labels, help, required, type settings, options with reorder, «يظهر فقط إذا»); reorder by drag **or** row menu «نقل لأعلى / لأسفل» (keyboard, live announcement, a field never moves above its trigger); copy; delete blocked while a path condition uses it (names the paths); max 30; live preview beside (sheet + [معاينة] below 640 px); save draft | `designer/FormTab.tsx`, `FieldEditor.tsx`, `PreviewDialog.tsx` |
| §3.3 | «من يقدّم»: everyone / rules (legal entities, org units, min service months, roles; AND) + always-allowed and never-allowed people; live count «ينطبق حالياً على …» (Arabic plurals) + sample list | `designer/AudienceTab.tsx` |
| §3.4 | «مسارات الموافقة»: the paths table + chain dialog; conditions pick form fields by name «النموذج › …», operators per type, values as option names / yes-no / riyals (sent in halalas) / day counts; each step shows «بعد N أيام بدون قرار: …»; self-skip note; fixed «إذا لم ينطبق أي مسار» row when no catch-all path exists; `AUTO_APPROVE` timeout | `designer/PathsTab.tsx`, `conditionInputs.tsx`, `ChainDialog.tsx` |
| §3.5 | «بعد الاعتماد»: requester always, subject, direct manager, roles (≤10), people (≤20); on reject: requester, subject; privacy note | `designer/AfterTab.tsx` |
| §3.6 | «تجربة»: pick an employee, fill the saved draft, dry run (`use_draft`) → may submit?, limit, path, who decides each step, fallback warnings, answer errors | `designer/TestTab.tsx`, `dryRunUi.tsx` |
| §3.7 | Publish review: server check (✗ blocking with sr «يمنع النشر», ⚠ warnings), field changes since last version, unsaved-tab warning, [نشر الإصدار n] with `expected_draft_version`; 409 → re-check with a note | `designer/PublishDialog.tsx` |
| §5 | `/requests/new[?for=<employee>]`: sticky search, recently used (from my last requests), types grouped by category, «متاح من {date}» when limited; «نيابةً عن موظف» picks the employee first; built-in types link to their own screens (leave → `/leave/mine`, attendance → `/time/attendance`, letters, loans) | `NewRequestPage.tsx` |
| §6 | `/requests/new/<code>`: description, fields in order (required `*` + `aria-required`, help `aria-describedby`, conditional fields announced politely), Hijri · Gregorian text under every date, client checks = server rules, error summary + focus first invalid, review screen (answers + «سيمر طلبك على: … ← …» from dry run), sticky send bar on phones; server `answers.{key}` errors map back inline; NOT_ELIGIBLE / LIMIT_REACHED sentences | `RequestFormPage.tsx`, `designer/RequestFormFields.tsx`, `formModel.ts` |
| §7 | «بيانات الطلب» on `/requests/<id>` (labels in the viewer's language, choices as labels, «1,250.00 ر.س», dates Hijri · Gregorian, employee as a profile link) + «نموذج الإصدار n»; facts list hidden for form requests; cancel hidden when `requester_can_cancel = false` | `designer/AnswersSection.tsx`, `RequestDetailPage.tsx` |

## Decisions (claude-web, sensible defaults — Owner speed rule)
| # | Decision | Why |
|---|----------|-----|
| W1 | Entry stays in the settings hub: the existing «أنواع الطلبات والموافقات» section → `/admin/request-types`. No new side-menu item. | Brief + spec 08. |
| W2 | Old addresses keep working: `/admin/request-types/<id>` (the old "approval paths of a type" page) now opens the designer; built-in types open on «مسارات الموافقة», company types on «عام». | Brief. |
| W3 | No new npm package. Reorder = native HTML5 drag + menu move up/down (keyboard, WCAG 2.5.7); forms = the repo's `Field`/`Input` pattern (the repo has no form library); dialogs/drawers = existing Radix `dialog.tsx`; table = `TableRegion`. | Brief: reuse first. |
| W4 | Each tab saves itself. General / audience / after-approval apply at once (server writes the type); the form is a draft until published. Tabs stay mounted after the first visit so unsaved edits survive tab switches; dirty tabs are marked and named in the publish dialog. | Contract shape (separate PUTs). |
| W5 | "New request" on `/requests` now opens the picker page; the old submit dialog (free "facts", subject as membership id) is removed — `subject_ref` is an EMPLOYEE id (checked in `backend/crates/approvals/src/requests.rs`). | Spec §5, contract. |
| W6 | English «بيانات الطلب» = "Request answers" (spec says "Request details", which is already the title of the details section on the same page). | Two regions, one name otherwise. |
| W7 | Amount conditions are typed in riyals and sent in halalas; date conditions as day counts with a hint. | Contract `FormField` units. |
| W8 | Preview below 640 px = full-screen drawer; field editor = drawer (full width at 390 px). | Spec §3.2 mobile. |
| W9 | "Recently used" = types of my last 20 requests that are still offered (no endpoint, no local storage). | Server data, no new call shape. |
| W10 | Mock engine (`requestDesignerMock.ts`): audience rules are not evaluated (no employee attributes in the approvals mock) — only `exclude` refuses; counts are synthetic (128 / rules). | Mocks match the contract shapes, not backend logic. |

## Contract gaps for the backend (NOT built, no endpoint invented)
| # | Gap | What the web does now |
|---|-----|-----------------------|
| G1 | No `GET /v1/approvals/request-types/{id}` | The designer reads the type from the list. |
| G2 | A built-in type's own module fields are not exposed (spec §3.2 "listed read-only") | Note «حقول وحدة {module} تبقى كما هي…» above the extra fields. |
| G3 | Step «إذا لم يوجد معتمد: تصعيد / تخطي» (spec §3.4) has no `StepSpec` field | Not shown (engine default = escalate to HR admin). |
| G4 | No catalogue of `employee.*` condition facts | «حقل آخر (اكتب اسمه)» free text, as before. |
| G5 | Employee «حفظ كمسودة» (spec §6) has no endpoint | Not built. |
| G6 | `ResubmitInput` has no `answers` → a RETURNED form request can't fix its answers | Resubmit dialog hides the facts editor for form requests (comment only). |
| G7 | 409 `LIMIT_REACHED` does not say where `next_allowed_on` is | Generic sentence + reload of the available list (which carries the date). |
| G8 | The list has no "publishable?" flag (spec §1 ⚠) | Badge «تعديلات غير منشورة» from `has_draft_form`. |
| G9 | `PublishIssue.path` format for `INACTIVE_PERSON` / `FIELD_REMOVED` not specified | Tolerant mapping: `chains[<id>]` → path name, `fields[i]` → field label. |
| G10 | Approver "inbox side panel" (spec §7) does not exist in the web | Answers on the request detail, which every inbox row opens. |
| G11 | Follow-up task (T-0148) and attachment field (T-0111) | Hidden (D6, D4). |

**Backend status after the fold-in into PR #383 (claude-backend, 2026-12-13):**
- G1 CLOSED: `GET /v1/approvals/request-types/{id}` (`getRequestType`, `approvals.type.read`). Web may switch from the list (follow-up).
- G3 CLOSED (backend): `StepSpec.if_no_actor` = ESCALATE (default) / SKIP; the last step is never skipped (escalates);
  dry-run marks a skipped step with `fallback_reason = "skipped"`. Web control in the step editor = follow-up (claude-web).
- G6 CLOSED (backend): `ResubmitInput.answers`, validated against the request's own form version. Web resubmit form
  for answers = follow-up (claude-web).
- G7 DEFINED: 409 details = `[{field: request_type_code, code: LIMIT_REACHED}, {field: next_allowed_on, code: <YYYY-MM-DD>}]`.
- G8 CLOSED: `RequestType.publishable` (no blocking publish-check error); the list shows «لا يمكن نشره بعد» (done in web).
- G9 DEFINED: `INACTIVE_PERSON` → `chains[<chain id>].steps[<i>]`, `FIELD_REMOVED` → `fields.<key>`,
  `CONDITION_FIELD_MISSING` → `chains[<chain id>].condition`, others `fields` / `chains` / `audience` / `form`.
- Still open (listed): G2, G4, G5, G10, G11.

## Acceptance criteria (spec 10 §10, web side)
- [x] 1 expense claim 1,250.00 → 3 steps, 500.00 → 2 steps — `designer.test.tsx` "checks answers, shows who decides…", "takes the two-step path…" (mock engine)
- [x] 2 draft type absent from picker; direct link says not available — "lists only the published types…", "says a draft type is not available…"
- [ ] 3 republish keeps old requests on v1 — backend (form_version stored; detail shows «نموذج الإصدار n»)
- [ ] 4 audience = API agreement — backend; UI count/preview built
- [x] 5 30-day limit → date shown, send disabled — "takes the two-step path… then reports the 30-day limit"
- [x] 6 required / range / conditional validation inline + server `answers.{key}` mapping — `formModel.test.ts` + form test
- [x] 7 delete of a field used in a condition blocked with path names — "blocks deleting a field…"
- [x] 8 answers in the viewer's language on the detail — form test (detail part); notifications = backend
- [ ] 9 built-in leave extra field — UI allows extra fields on built-ins; module-field list = G2
- [x] 10 390 px routes in `narrow-screens.spec.ts`; keyboard reorder test; ar + en; Hijri · Gregorian text under dates

## Evidence (filled by owner before moving to review/)
- Local (1 GB free RAM: no build, no full suite, single files with `--maxWorkers=1`):
  - `tsc -p web/tsconfig.json` → 0 errors
  - `eslint --max-warnings=0 src/modules/approvals src/mocks src/modules/leave/leave.test.tsx` → clean
  - `vitest run src/modules/approvals/designer` → 21/21 (formModel 11, designer 10)
  - `vitest run src/modules/approvals/approvals.test.tsx` → 13/13
  - `vitest run src/modules/{leave,time,notifications,letters,discipline,eos,loans,payroll} src/app src/modules/settings` → all green (leave 1 test rewritten)
  - `packages/i18n` vitest → 28/28 (key parity, Arabic script, plural sets)
- CI: ci-gate result posted on the PR (pushed once at the end).
- NOT tested here: Playwright narrow-screens run, full web suite, production build + bundle budget, real-browser RTL check, against the real backend (not built yet).

## Log
- 2026-12-13 claude-web: card created from T-0147; branch from 99b6f229 + origin/main a544e999 merged; built all of spec 10 web parts; tests; PR to `task/T-0147-request-designer`.
- 2026-12-13 claude-security: reviewed inside PR #383 (fast lane): APPROVE; ci-gate green on 679dc2e9. Web
  follow-ups s383-6..9 in T-0116. Merged to main with #383. Done.
