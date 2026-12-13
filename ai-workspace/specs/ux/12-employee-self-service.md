# 12 — The employee's own area: one complete place for everything about me

> Card T-0159 (backend B1–B2, web W1–W2) · Status: DRAFT v1.0 for build (claude-ux, 2026-12-13) · Conventions,
> states, terms: README.md · Sources: `web/src/modules/me/**`, `App.tsx` routes, `layout/NavLinks.tsx`
> (`SELF_SERVICE_NAV`, `SELF_SERVICE_GROUP`), contract `/v1/me/*`, migration 0026, specs 03 (my account), 05, 07 §7,
> 09 §7–8, 10 §5, 11, 13 · the private behaviour map (coverage only; the employee side is our own design by Owner
> decision). CONSTRAINTS rule 20. **[A#]** assumption · **[D#]** decision for orch (§14).

## 0. What exists today and what is missing (inventory 2026-12-13)
| Area | Today | Missing (this spec) |
|------|-------|---------------------|
| Home | `/me` (or `/` for employee-only users): schedule, attendance today, leave balances, pending requests count, custody (+ inline «استلمت»), latest payslip, recent letters, open violations; `GET /v1/me/summary` | «بحاجة لإجراء منك» strip, quick actions, loans card, tasks card, documents-expiring card, latest notifications; summary fields for them (§1) |
| Navigation | employee-only users: flat list of 11 links; others: group «my» with 5 links; `/notifications` only via the bell | one ordered group «مساحتي» for everyone, same order; notifications in the menu; phone bottom bar (§2) |
| My profile | **absent** — no page, no `/v1/me/profile`; `people.employee.read` is HR-only and can't be granted at self reach | `/me/profile` read-only with masked identifiers (§3) |
| Profile change requests | **absent** | `/me/profile` «طلب تعديل» → approval type `profile_change`, applied on approval (§4) |
| My documents + expiry | **absent** (document APIs HR-only; DOCUMENT_EXPIRING goes to HR only) | `/me/documents` with expiry chips, renewal request, notice to the employee (§5) |
| Attendance + corrections | `/time/attendance` calendar, totals, «تصحيح» dialog, my corrections | link each correction to «طلباتي»; nothing else (§6) |
| Schedule | `/me/schedule` + home card | — |
| Leave | `/leave/mine` balances, request dialog, my leave list | balance breakdown (entitled, used, booked, carried, expiring) per type (§7) |
| All my requests | `/requests` (approval requests I submitted; leave and corrections can't be started there; loans, letters not shown together per inventory) | one list of every request I made **or that is about me**, any module, start any type from one picker (§8) |
| Payslips | `/me/payslips` list + PDF; `GET /v1/me/payslips/{run_id}` JSON unused | payslip detail page, year totals (§9) |
| Loans | `/loans/mine`, `/loans/{id}`, request dialog | spec 13 §2–§6 |
| Custody | `/custody/mine` + home receipt button | spec 13 §14, §18 |
| Letters | `/letters/mine` request, status, PDF | status timeline + share the verify code (§10) |
| Violations | `/me/violations[/id]` complete (spec 09) | — |
| Tasks | **absent** | spec 11 «مهامي» + home card (§1) |
| Notifications | bell, dropdown, `/notifications` (all / unread, mark read) | menu entry, grouping by day, my preferences (§11) |
| My account | account menu: company switch, identity-provider links (profile, security, devices), sign out; `/me/access` read-only | `/me/account` in-app page for language, calendar, digits, notification preferences; security stays with the identity provider (spec 03, ADR-0017) (§12) |

## 0.1 Who and why
The employee (and every manager / HR person in his own capacity) wants, on a phone, in under a minute: what needs
my action, my balances, my pay, my requests and where each one is stuck, my papers that are about to expire. HR
wants fewer "what is my balance / where is my request / send me my payslip" questions.
**Design rules for this area:** phone first (390 px is the main design); one primary action per card; employee words,
not HR words (§13 copy); own data only, read through dedicated `/v1/me/*` endpoints (no `employee_id` in the URL —
the server takes it from the session) **[D1]**; identifiers masked by default.

## 1. Home — `/me` (and `/` for employee-only users)
```
┌ مساء الخير، فهد ─────────────────────────────── 14 جمادى الآخرة · 13 ديسمبر ┐
│ ┌ بحاجة لإجراء منك (3) ──────────────────────────────────────────────┐    │
│ │ • تأكيد استلام عهدة: حاسب محمول                     [ تأكيد ]       │    │
│ │ • تنتهي هويتك خلال 20 يوماً                          [ التفاصيل ]    │    │
│ │ • طلب أُعيد إليك للتعديل: خطاب تعريف                 [ فتح ]         │    │
│ └────────────────────────────────────────────────────────────────────┘    │
│ [ طلب إجازة ] [ تصحيح حضور ] [ طلب خطاب ] [ طلب سلفة ] [ طلب آخر… ]          │
│ ┌ اليوم: 8:00 ص – 5:00 م ┐ ┌ حضور اليوم ┐ ┌ رصيد الإجازات ┐ ┌ مهامي (2) ┐      │
│ ┌ آخر راتب ┐ ┌ سلفي ┐ ┌ عهدي ┐ ┌ خطاباتي ┐ ┌ وثائقي ┐ ┌ آخر الإشعارات ┐            │
└──────────────────────────────────────────────────────────────────────────┘
```
| Element | Content | Goes to | Shown when |
|---------|---------|---------|-----------|
| Greeting | «صباح الخير / مساء الخير، {first_name}» (tenant time) + today Hijri · Gregorian | — | always |
| «بحاجة لإجراء منك (n)» | ordered by urgency, max 5 + «عرض الكل (n)»: custody receipts (C1), violation statement / objection window (spec 09 S1/S3), requests RETURNED to me, my tasks overdue/today (spec 11), documents expiring ≤ 30 days or expired, loan change decision to read, payslip not yet opened (no) | each line's button | hidden when nothing; then a calm line `me.home.all_clear` |
| Quick actions | طلب إجازة → leave dialog · تصحيح حضور → `/time/attendance` (today selected) · طلب خطاب → letter dialog · طلب سلفة → `/loans/new` · طلب آخر… → `/requests/new` (spec 10 §5) | — | each needs its submit permission; hidden otherwise |
| Cards (fixed order) | schedule · attendance today · leave balances · **my tasks** (3 nearest due) · latest payslip · **my loans** (outstanding + next instalment) · custody · letters · **my documents** (nearest expiry) · **latest notifications** (3) · violations (only if any open) | card title link → the area page | a card is hidden when its summary section is null (no permission / no employee link) |
States: Loading = card skeletons · Not linked to an employee = existing empty state · Error per card (one card failing
never blanks the page) · Stale-day notice (existing). Mobile 390: strip first, quick actions as a horizontal scroll
row in their own labelled region, cards single column.

## 2. Navigation — group «مساحتي» (same for every user)
Order: الرئيسية · ملفي · وثائقي · حضوري · جدولي · إجازاتي · طلباتي · رواتبي · سلفي · عهدي · خطاباتي · مخالفاتي · مهامي ·
الإشعارات · حسابي. Employee-only users see only this group; others see it under their work groups (collapsed state
remembered per viewer). Routes stay where they are today (`/leave/mine`, `/loans/mine`, …) — no URL moves **[D2]**.
Phone (< 640 px): bottom bar with 5 items — الرئيسية · طلباتي · مهامي · الإشعارات (badge) · المزيد (opens the full
group as a sheet). Labels always visible (no icon-only), 44 px targets.

## 3. My profile — `/me/profile` (new)
Read-only cards; each card has «طلب تعديل» when it holds editable fields (§4).
| Card | Fields | Notes |
|------|--------|-------|
| البيانات الشخصية | name ar / en · nationality · date of birth (Hijri · Gregorian) · marital status · ID type + number (masked `•••• 1234`, [إظهار]) | reveal is local, not audited (own data) **[D3]** |
| التواصل | mobile (LTR) · personal email (LTR) · national address · emergency contact (name, relation, phone) | — |
| الوظيفة | employee code (LTR) · job title · org unit · direct manager · legal entity · work location · hire date · contract type · contract end · probation end | read-only always (HR changes these) |
| الراتب | basic · allowances by type · total — hidden behind [عرض الراتب] each visit **[D3]** | only if `payroll.payslip.read_own` |
| الحساب البنكي | bank · IBAN masked `SA•• •••• •••• 1234` | change = request (§4) |
States: Loading · Not linked → `me.profile.not_linked` · Error · Denied. Mobile: cards stacked; long values wrap; all
identifiers in `<bdi dir="ltr">`.

## 4. Profile change requests (new approval type `profile_change`)
| Field group | How it changes **[D4]** |
|-------------|-----------------------|
| Mobile, personal email, national address, emergency contact | **direct save** by the employee (form in a sheet), audited, HR notified (digest); mobile change re-verified only if used for sign-in (identity provider) |
| Marital status, name spelling (ar/en), ID number / expiry, passport, education | **request** → approval chain (default: HR officer) → applied automatically on approval with an effective date |
| Bank account (IBAN) | **request** → HR officer; IBAN format + Saudi bank code check; applied to the first payroll run not yet calculated; existing alert BANK_ACCOUNT_CHANGED fires; attachment (bank letter) after T-0111 |
| Job, salary, manager, contract | not requestable here (HR-owned); copy `me.profile.hr_owned` |
Request form shows «الحالي → الجديد» per field and a note (0–300). The request appears in «طلباتي» (§8) with the
standard timeline; on approval the profile shows the new value with «حُدّث في {date}». Rejected → reason shown.
Server: `POST /v1/me/change-requests` with field codes from a fixed list (never free field names); the approver sees
old and new values; values never in notifications or logs.

## 5. My documents — `/me/documents` (new)
```
┌ وثائقي ───────────────────────────────────────────────────────────┐
│ الهوية الوطنية / الإقامة   •••• 1234   تنتهي 02 يناير 2027   ⚠ خلال 20 يوماً  › │
│ جواز السفر               •••• 5678   تنتهي 10 مايو 2029     سارية           › │
│ رخصة القيادة              —          منتهية منذ 3 أيام       ⛔ منتهية        › │
└───────────────────────────────────────────────────────────────────────────┘
```
| Element | Rules |
|---------|-------|
| Row | type · number (masked) · expiry Hijri · Gregorian · chip with text + icon: سارية / تنتهي خلال {n} يوماً (≤ `alerts.lead_days`, default 30) / منتهية · who renews: «تجددها الشركة» or «تجددها أنت» (document type option) |
| Detail (sheet) | issue date · expiry · issuing place · [عرض الملف] (after T-0111) · [تحديث بيانات الوثيقة] → change request §4 with new number / expiry (+ file after T-0111) |
| Notice to the employee | DOCUMENT_EXPIRING also goes to the employee for his own documents (setting `alerts.notify_employee_documents`, default on) **[D5]**; the HR notice stays |
| Empty | `me.docs.empty` |
Tasks: spec 11 §8.1 «تجديد وثيقة» goes to the renewer (company → HR role, employee → himself).

## 6. Attendance — `/time/attendance` (exists)
Keep as is. Add: each correction row links to its request in «طلباتي»; the home strip shows corrections RETURNED to
me; month totals get the plural copy rules (README §4). Punching from the web/phone is out of scope here.

## 7. Leave — `/leave/mine` (exists, extended)
Balance card per type → [التفاصيل] opens a breakdown: الاستحقاق السنوي · المكتسب حتى اليوم · المستخدم · المحجوز
(approved, not taken) · المرحّل من العام السابق · ينتهي في {date} (if carry-over expires) · المتاح. Same numbers as the
leave engine (`GET /v1/me/leave/balances/{type}/breakdown`, new). Request flow unchanged.

## 8. All my requests — `/requests` («طلباتي», extends 05 §3)
| Control | Choices / default | Does |
|---------|-------------------|------|
| Tabs | مفتوحة (default) · منتهية | — |
| Filter | النوع (every type incl. leave, correction, loan, loan change, letter, custody, profile change, custom) · الحالة | URL-synced |
| Row | type · number (LTR) · submitted on · «عن: {employee}» if filed on my behalf or by me for someone else · status badge · current step «لدى: {role or person}» · waiting time «منذ {n} أيام» | → `/requests/{id}` (existing detail with cancel / resubmit) |
| [+ طلب جديد] | opens the spec 10 §5 picker; leave and correction types route to their own forms (today they are excluded) | — |
Scope: requests I submitted **and** requests about me submitted by others (on behalf) — server `GET /v1/me/requests`
**[D6]**. Violations are not requests (they live in «مخالفاتي»). Empty `me.requests.empty` + [طلب جديد].

## 9. My pay — `/me/payslips` (exists, extended)
- New payslip page `/me/payslips/:run_id` from the existing JSON: period · earnings lines · deductions lines (loan
  instalment with loan link, carried amounts with reason, violation deductions with case link) · GOSI share · net ·
  bank (masked) · [تحميل PDF].
- Year strip at the top: «إجمالي {year}: الصافي {amount}» with year picker (Gregorian; Hijri label).
- Link «طلب شهادة راتب» → letter request with the salary-certificate type pre-selected (if configured).

## 10. Letters — `/letters/mine` (exists, extended)
Row adds status timeline (طلب → اعتماد → إصدار) and, once issued, the public verify code (LTR, copy button) so a bank
can check it. Nothing else changes.

## 11. Notifications — `/notifications` (exists, extended)
In the «مساحتي» group with the unread badge. Grouped «اليوم / أمس / هذا الأسبوع / أقدم». Header link «تفضيلات
الإشعارات» → §12. Every kind routes to its page (existing `notificationHref`, plus `TASK_*` → `/tasks/{id}`,
`LOAN_*` → `/loans/{id}`, `DOCUMENT_EXPIRING` (own) → `/me/documents`).

## 12. My account — `/me/account` (in-app part of spec 03)
| Section | Controls | Stored |
|---------|----------|--------|
| اللغة والعرض | language ar / en · calendar: هجري أولاً / ميلادي أولاً / ميلادي فقط · digits (Western default) | user preferences (per user, all companies) |
| الإشعارات | per kind group (طلباتي، مهامي، رواتبي، عهدي وسلفي، وثائقي، مخالفاتي): on / off; legal and action-needed kinds (violation, custody receipt, request returned) can't be turned off — shown locked with `me.prefs.locked` | per membership |
| الأمان | links to the identity provider: password, two-step verification, devices (opens in the same tab, returns here) | identity provider (ADR-0017) |
| صلاحياتي | link to `/me/access` (existing) | — |

## 13. Copy (Arabic first)
| Key | Arabic | English |
|-----|--------|---------|
| me.nav.group | مساحتي | My space |
| me.nav.home / profile / documents / attendance / schedule / leave / requests / pay / loans / custody / letters / violations / tasks / notifications / account | الرئيسية / ملفي / وثائقي / حضوري / جدولي / إجازاتي / طلباتي / رواتبي / سلفي / عهدي / خطاباتي / مخالفاتي / مهامي / الإشعارات / حسابي | Home / My profile / My documents / My attendance / My schedule / My leave / My requests / My pay / My loans / My items / My letters / My violations / My tasks / Notifications / My account |
| me.nav.more | المزيد | More |
| me.home.greet.morning / evening | صباح الخير، {name} / مساء الخير، {name} | Good morning, {name} / Good evening, {name} |
| me.home.needs_action | بحاجة لإجراء منك ({n}) | Needs your action ({n}) |
| me.home.all_clear | لا يوجد ما يحتاج إجراءً منك الآن. | Nothing needs your action right now. |
| me.home.action.custody / doc_expiring / doc_expired / request_returned / task_overdue / task_today / violation | تأكيد استلام عهدة: {item} / تنتهي {document} خلال {days} / انتهت {document} / طلب أُعيد إليك للتعديل: {type} / مهمة متأخرة: {title} / مهمة تستحق اليوم: {title} / مخالفة بانتظار إفادتك | Confirm receipt: {item} / {document} expires in {days} / {document} has expired / Request returned to you: {type} / Overdue task: {title} / Task due today: {title} / A violation awaits your statement |
| me.home.quick.leave / correction / letter / loan / other | طلب إجازة / تصحيح حضور / طلب خطاب / طلب سلفة / طلب آخر… | Request leave / Fix attendance / Request a letter / Request a loan / Other request… |
| me.home.card.tasks / loans / documents / notifications | مهامي / سلفي / وثائقي / آخر الإشعارات | My tasks / My loans / My documents / Latest notifications |
| me.profile.title | ملفي | My profile |
| me.profile.card.personal / contact / job / salary / bank | البيانات الشخصية / التواصل / الوظيفة / الراتب / الحساب البنكي | Personal details / Contact / Job / Salary / Bank account |
| me.profile.reveal / hide | إظهار / إخفاء | Show / Hide |
| me.profile.show_salary | عرض الراتب | Show salary |
| me.profile.request_change | طلب تعديل | Request a change |
| me.profile.edit_contact | تعديل بيانات التواصل | Edit contact details |
| me.profile.hr_owned | تُحدِّث الموارد البشرية بيانات الوظيفة والراتب. للاستفسار تواصل معهم. | HR updates job and salary details. Contact them with questions. |
| me.profile.updated_on | حُدّث في {date} | Updated on {date} |
| me.profile.not_linked | حسابك غير مرتبط بملف موظف بعد. تواصل مع الموارد البشرية. | Your account isn't linked to an employee record yet. Contact HR. |
| me.change.current / new | الحالي / الجديد | Current / New |
| me.change.sent | أُرسل طلب التعديل، وسيظهر التغيير بعد اعتماده. | Change request sent. It shows after approval. |
| me.change.iban_next_run | يُطبَّق الحساب الجديد على أول مسير رواتب لم يُحتسب بعد. | The new account applies from the first payroll not yet calculated. |
| me.docs.title / empty | وثائقي / لا توجد وثائق مسجّلة لك. | My documents / No documents recorded for you. |
| me.docs.valid / expiring / expired | سارية / {n, plural, zero {تنتهي اليوم} one {تنتهي خلال يوم واحد} two {تنتهي خلال يومين} few {تنتهي خلال # أيام} many {تنتهي خلال # يوماً} other {تنتهي خلال # يوم}} / منتهية | Valid / {n, plural, =0 {Expires today} one {Expires in # day} other {Expires in # days}} / Expired |
| me.docs.renewer.company / self | تجددها الشركة / تجددها أنت | Renewed by the company / Renewed by you |
| me.docs.update | تحديث بيانات الوثيقة | Update document details |
| me.leave.breakdown.* | الاستحقاق السنوي / المكتسب حتى اليوم / المستخدم / المحجوز / المرحّل من العام السابق / ينتهي في {date} / المتاح | Yearly entitlement / Earned to date / Used / Booked / Carried from last year / Expires on {date} / Available |
| me.requests.title / empty | طلباتي / لا توجد طلبات. ابدأ بطلب جديد. | My requests / No requests yet. Start a new one. |
| me.requests.about | عن: {employee} | For: {employee} |
| me.requests.with | لدى: {actor} | With: {actor} |
| me.requests.waiting | {n, plural, zero {منذ اليوم} one {منذ يوم واحد} two {منذ يومين} few {منذ # أيام} many {منذ # يوماً} other {منذ # يوم}} | {n, plural, =0 {since today} one {# day} other {# days}} |
| me.pay.year_total | إجمالي {year}: الصافي {amount} | {year} total: net {amount} |
| me.pay.salary_cert | طلب شهادة راتب | Request a salary certificate |
| me.letters.verify_code | رمز التحقق من الخطاب | Letter verification code |
| me.notif.prefs | تفضيلات الإشعارات | Notification preferences |
| me.notif.group.today / yesterday / week / older | اليوم / أمس / هذا الأسبوع / أقدم | Today / Yesterday / This week / Older |
| me.prefs.locked | هذا الإشعار يصلك دائماً لأنه يتطلب إجراءً منك. | You always get this one because it needs your action. |
| me.account.title | حسابي | My account |
| me.account.calendar.hijri_first / gregorian_first / gregorian_only | هجري أولاً / ميلادي أولاً / ميلادي فقط | Hijri first / Gregorian first / Gregorian only |

## 14. Data, API and permissions (contract first)
| Change | Detail |
|--------|--------|
| `GET /v1/me/summary` | add `needs_action[]` (kind, entity ref, due, label params), `tasks {open, overdue, nearest[3]}`, `loans {outstanding, next_amount, next_month}`, `documents {nearest_expiry, expiring_count, expired_count}`, `notifications_latest[3]` — each null when not readable |
| `GET /v1/me/profile` (new) | own employee record cards §3; salary only with `payroll.payslip.read_own`; identifiers masked server-side unless `?reveal=identifiers` (still own data) |
| `PATCH /v1/me/contact` (new) | direct fields §4; audited; HR digest notice |
| `POST/GET /v1/me/change-requests` (new) | fixed field codes; approval type `profile_change`; applied on approval by the people crate (decision job) |
| `GET /v1/me/documents` (new) | own documents with expiry status; renewer per type |
| `GET /v1/me/requests` (new) | union of submitted-by-me and about-me requests, all types, with current step and age |
| `GET /v1/me/leave/balances/{type}/breakdown` (new) | §7 numbers |
| `GET/PUT /v1/me/preferences` (new) | language, calendar, digits (user) + notification mutes (membership); locked kinds refused (400) |
| Alerts | DOCUMENT_EXPIRING to the employee for own documents (setting `alerts.notify_employee_documents`, default on); `notificationHref` additions |
| Permissions (seed EMPLOYEE, MANAGER, HR_*) | `people.employee.read_own` «عرض ملفي» · `people.contact.update_own` «تعديل بيانات تواصلي» · `people.change_request.submit` «طلب تعديل بياناتي» · `people.document.read_own` «عرض وثائقي» · approver side: `people.change_request.decide` (HR officer, reach) |
Own-data endpoints never accept an employee id; tenant + membership from the session; isolation tests for
`profile_change_requests` and preferences.

## 15. Decisions for claude-orch to check
| # | Decision | Why |
|---|----------|-----|
| D1 | Own data via dedicated `/v1/me/*` endpoints (no employee id in the URL) | No way to ask for someone else's data by changing an id |
| D2 | Keep existing routes; unify through one ordered menu group «مساحتي» and a phone bottom bar | No broken links; one mental map |
| D3 | Identifiers and salary masked / hidden until tapped; not audited (own data) | Phones are used in public; auditing own views adds noise |
| D4 | Contact fields saved directly (audited); identity, marital, bank and names by approval request; job/salary not requestable | Fast for harmless data, controlled for data that changes pay or legal records |
| D5 | Document-expiry notices also go to the employee (setting, default on) | The employee often has to act (renew a licence, bring a passport) |
| D6 | «طلباتي» shows requests I made and requests about me | Someone filing on my behalf must not hide a request from me |
| D7 | Locked notification kinds (action needed / legal) can't be muted | Muting a violation notice could cost a right |

## 16. Acceptance checks (with test ideas)
1. Employee with no HR role: menu shows only «مساحتي» in the stated order; phone shows the 5-item bottom bar with labels.
2. Home strip lists a pending custody receipt, an expiring ID (20 days) and a returned request; each button lands on
   the right page; with nothing pending → `me.home.all_clear`. One failing summary section leaves the others visible.
3. `/me/profile` shows own data; ID and IBAN masked until «إظهار»; salary hidden until «عرض الراتب»; job card has no
   edit; another employee's data is unreachable (no id parameter exists — API test).
4. Change mobile → saved directly, audit event, HR digest; change IBAN → request; after approval the next uncalculated
   run uses it; a calculated run keeps the old one (payroll test).
5. `/me/documents`: expiry chips at 31 / 30 / 0 / −3 days give سارية / تنتهي خلال 30 يوماً / تنتهي اليوم / منتهية; the
   employee gets DOCUMENT_EXPIRING when the setting is on.
6. «طلباتي» includes a loan filed by HR on my behalf with «عن: …» and «لدى: …»; leave can be started from «طلب جديد».
7. Payslip page lines sum to net; loan line links to the loan; year total equals the sum of locked payslips.
8. Preferences: muting «رواتبي» stops PAYSLIP_AVAILABLE; muting a locked kind → 400 and the toggle is shown locked.
9. 390 px: no horizontal scroll, 44 px targets, one primary action per card; Arabic + English; Hijri · Gregorian per
   preference; screen reader reads the strip count and each chip text (not colour only).
