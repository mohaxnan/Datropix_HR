# UX SPECS — screen flows, text wireframes, Arabic copy

> Owner: claude-ux · Card: T-0039 · Status: DRAFT v0.2 (review fixes from claude-web + claude-qa, PR #14) · 2026-12-08
> Source specs: specs/platform-core.md v1.0, specs/approvals-engine.md v1.0 · Visual rules: architecture/design-system.md v1.0
> If this folder and a module spec disagree, the module spec wins — file an issue, do not guess.

## What lives here (and what must not)
- Text wireframes, states, UI copy (Arabic first + English), RTL and accessibility notes for each screen.
- NOT here: code (exception: `email-templates/`, the minijinja text catalog of T-0173 that claude-backend copies unchanged), i18n JSON (claude-web generates it from the copy tables), API shapes (contracts/openapi.yaml),
  real personal data (all examples are synthetic — CONSTRAINTS rule 21), any text copied from Jisr (rule 20).

| File | Screens |
|------|---------|
| [01-auth.md](01-auth.md) | Login · Choose company · MFA verify · Recovery code · MFA setup · Forgot password · Reset password · Accept invitation · Session timeout |
| [02-company-admin.md](02-company-admin.md) | Company profile + legal entities · Users · Roles & permissions matrix · Settings · Audit log |
| [03-my-account.md](03-my-account.md) | My account (profile/language, password, MFA, recovery codes, sessions) |
| [04-privacy-center.md](04-privacy-center.md) | Privacy center: consent ledger, data map, retention + legal holds, data-subject requests, disclosure log, sub-processors, incidents |
| [05-approvals.md](05-approvals.md) | Request types list/editor · My requests · Approvals inbox · Request detail + timeline |
| [06-roles-permissions.md](06-roles-permissions.md) | Roles list · Role page (permission tree with reach, users, history) · Compare · New role · User access · Assign role · Who can (T-0145; replaces 02 §3) |
| [07-shifts-roster.md](07-shifts-roster.md) | Work patterns list/editor · Roster (draft → publish) · Assign schedule · Publish review · Special cases · My schedule (T-0144) |
| [08-settings-hub.md](08-settings-hub.md) | Settings hub with search · Section pages · Setup checklist (T-0146; extends 02 §4) |
| [09-violations.md](09-violations.md) | Violations list · Record (page) · Case page · Objections queue · Answer objection · Rule table · Fines register · Penalty sheet · My violations · My violation page (T-0143 on T-0142) |
| [10-request-designer.md](10-request-designer.md) | Request types list · New type · Type designer (general, form, audience, paths, after approval, test) · Publish review · New request picker · Request form (T-0147; extends 05 §1–§3) |
| [11-tasks.md](11-tasks.md) | Tasks list (mine / assigned by me / all) · Board · Task page with proof · New task · Reminders · Templates · Automatic tasks and plans (onboarding, exit clearance) · Report (T-0148) |
| [12-employee-self-service.md](12-employee-self-service.md) | «مساحتي»: home with "needs your action" · menu + phone bar · My profile + change requests · My documents · Leave breakdown · All my requests · Payslip page · Notifications · My account preferences (T-0159) |
| [13-loans-custody-lifecycle.md](13-loans-custody-lifecycle.md) | Loans: request with eligibility + preview · approver panel · payment record · loan page · postpone / reschedule / early settlement · close + EOS · HR list with totals · policy. Custody: types · asset page · requests · hand-over + employee receipt / dispute · transfer · return · damage case · exit clearance · my items (T-0154) |
| [14-payroll-handover-history.md](14-payroll-handover-history.md) | Payroll slice 1: deduction / addition from the employee's file (which month, recalculation guard) · Salary handover sheet (page, A4 PDF, Excel) · Previous salaries in the employee's file · Names in the payroll report Excel (T-0168) |
| [15-attendance-month-sheet.md](15-attendance-month-sheet.md) | Monthly attendance sheet: exceptions with one action each · bulk decisions · confirm, reopen · differences after confirmation · manager and employee views · print and Excel · payroll gate · deduction settings (T-0149) |
| [16-pay-the-month.md](16-pay-the-month.md) | Paying the month: payments page with "still due" · record / undo · employee's answer and signed sheet · with the next salary · payment lists · hold, returned transfer · method and checks; statuses, allowed moves, sums (T-0150) |
| [17-email-notifications.md](17-email-notifications.md) | Notification e-mails (subject, one / grouped / daily / weekly / test, footer) · Company e-mail settings · Mail log + blocked addresses · My e-mail choices · `EMAIL_DELIVERY_FAILING` · every refusal (T-0173 S0). Templates: [email-templates/](email-templates/README.md) (minijinja, copied by claude-backend) |
| [19-prehire-steps.md](19-prehire-steps.md) | The new hire's own file at `/prehire`, step by step, phone first: steps from the chosen sections · save on "save and continue" · progress + step list · back to a step · review and send · sent back by HR · 320 px RTL + focus order · ar / en copy (T-0264 S3) |

---

## 1. How to read a wireframe
```
┌ … ┐   a region (card, dialog, drawer)       [ زر ]  a button (primary first in reading order)
( ) / (•)  radio · [ ] / [x] checkbox            ▾  select / menu            ⟨ ⟩ an input field
{key}  a copy key from the screen's copy table   …  repeated rows
```
Wireframes are drawn **in RTL** (as the Arabic user sees them): the start edge is on the RIGHT.
English mirrors everything except the exceptions listed under each screen's "RTL notes".

## 2. App shell (every signed-in screen)
```
┌──────────────────────────────────────────────────────────────────────────────┐
│ [شعار الشركة] اسم الشركة ▾     ⟨ 🔍 بحث ⟩               🔔  العربية/EN  (ن) ▾ │  ← top bar
├───────────────────────────────────────────────────────────────┬──────────────┤
│                                                               │ الرئيسية     │
│  مسار التنقل: الإعدادات › المستخدمون                         │ الطلبات      │
│  عنوان الصفحة                         [ إجراء رئيسي ]         │ الموافقات    │
│  ─────────────────────────────────────────────────────        │ ──────────   │
│  المحتوى                                                      │ إدارة الشركة │
│                                                               │ الخصوصية     │
└───────────────────────────────────────────────────────────────┴──────────────┘
                                                                  ↑ side nav at inline-start
```
- Company switcher (اسم الشركة ▾) appears only if the user has more than one membership. Switching = new
  session (spec §5, ADR-0002 A1.4) → copy `shell.switch.confirm`: "سيتم فتح جلسة جديدة لشركة {name}. أي تعديل غير محفوظ سيضيع."
- Nav items the user has no permission for are **hidden**; a deep link to them shows the Denied state
  (hiding is never the security — spec §6).
- Each page has exactly one `<h1>` (the page title); `<main>` landmark; skip link "تخطَّ إلى المحتوى / Skip to content" first in tab order.

## 3. State patterns (QUALITY E — every screen has all four)
| State | Pattern | Default copy (ar · en) |
|-------|---------|------------------------|
| Loading | Skeleton of the real layout (rows/cards), no spinner-only pages. `aria-busy="true"` on the region; a visually hidden live text "جارٍ التحميل…". After 10 s show "يستغرق التحميل وقتاً أطول من المعتاد" | `state.loading` جارٍ التحميل… · Loading… |
| Empty | Icon + one-line reason + the next action button (if the user may act) | per screen |
| Error | What happened + what to do + [إعادة المحاولة]. Show `request_id` as "رمز المرجع" (LTR, copyable) so support can trace it — never a stack trace or raw server text | `state.error.title` تعذّر تحميل البيانات · Couldn't load the data. `state.error.body` تحقّق من اتصالك ثم أعد المحاولة. إذا تكرّر الخطأ، أرسل رمز المرجع للدعم. · Check your connection and try again. If it keeps happening, send the reference code to support. `state.error.ref` رمز المرجع · Reference code `action.retry` إعادة المحاولة · Try again |
| Denied | Lock icon + reason + who can grant it; NO data, NO counts (counts leak) | `state.denied.title` ليست لديك صلاحية لهذه الصفحة · You don't have access to this page. `state.denied.body` اطلب الصلاحية من مالك الحساب أو مدير الموارد البشرية في شركتك. · Ask your company's account owner or HR admin for access. `action.back_home` العودة للرئيسية · Back to home |
| Stale (mirrored data only) | Source + freshness chip (design-system §4) | `state.source` من {source} · قبل {n, plural, zero {أقل من دقيقة} one {دقيقة} two {دقيقتين} few {# دقائق} many {# دقيقة} other {# دقيقة}} · From {source} · {n, plural, =0 {less than a minute} one {# min} other {# min}} ago |
| Saving / saved | Button shows busy state and is disabled; success = toast (role=status), failure = inline alert (role=alert) near the form, values kept | `toast.saved` تم الحفظ · Saved `error.save` لم يتم الحفظ. لم نغيّر شيئاً، راجع الحقول ثم حاول مرة أخرى. · Not saved. Nothing was changed — check the fields and try again. |
| Session ended (401 mid-work) | Dialog, not a redirect that loses the form | see 01-auth.md §9 |

Validation: inline under the field, linked by `aria-describedby`, field gets `aria-invalid="true"`;
on submit, focus moves to an error summary at the top listing each error as a link to its field.

## 4. Copy rules (Arabic first)
1. **Register:** clear Modern Standard Arabic with everyday Gulf word choice; short sentences; address the
   user directly ("أدخل", "اختر"). No dialect slang in the UI (reads informal in HR); no machine-translated phrasing.
2. **Write Arabic first, then English.** English is a translation of meaning, not word-for-word.
3. Buttons = verb + object when ambiguous ("حفظ التغييرات", "دعوة مستخدم"); never "موافق/OK" on a
   destructive dialog — name the action ("إيقاف المستخدم").
4. Errors say what happened + what to do. Never blame ("أدخلت خطأ") → neutral ("البريد غير صحيح الصيغة").
5. Gender-neutral where possible (imperatives work for both; avoid "عزيزي"). Names of people never
   gendered by the system: we don't store gender, so **no verb or pronoun may agree with a `{name}`-type
   placeholder** (`{inviter}`, `{from}`, `{actor}`, `{employee}`…). Use a noun or a passive form instead:
   «وصلتك دعوة من {inviter}», «تفويض من {from} إلى {to}», «صُعِّد إلى {actor}». For a third person the
   system talks about, use "المستخدم / الموظف" + noun phrases, not "خروجه / بياناته".
6. Numbers: Western digits by default (design-system §2). Every count gets Arabic number agreement →
   written in these files as ICU plural (`zero/one/two/few/many/other`). claude-web converts each ICU message to
   i18next plural-suffix keys (`_zero/_one/_two/_few/_many/_other`, from Intl.PluralRules) — ICU is the source
   format only. English has no `zero` category: English copy uses `=0` (→ i18next `_zero`).
   Allowed without a plural: a bare number after a label or colon ("المتبقية: 3", tab badges "(5)", "3 من 10").
   Durations are rendered with the shared unit keys below, then inserted as a noun phrase:
   | Key | Arabic | English |
   |-----|--------|---------|
   | unit.seconds | {n, plural, one {ثانية واحدة} two {ثانيتان} few {# ثوانٍ} many {# ثانية} other {# ثانية}} | {n, plural, one {# second} other {# seconds}} |
   | unit.minutes | {n, plural, one {دقيقة واحدة} two {دقيقتان} few {# دقائق} many {# دقيقة} other {# دقيقة}} | {n, plural, one {# minute} other {# minutes}} |
   | unit.hours | {n, plural, one {ساعة واحدة} two {ساعتان} few {# ساعات} many {# ساعة} other {# ساعة}} | {n, plural, one {# hour} other {# hours}} |
   | unit.days | {n, plural, one {يوم واحد} two {يومان} few {# أيام} many {# يوماً} other {# يوم}} | {n, plural, one {# day} other {# days}} |
   | unit.less_than_hour | أقل من ساعة | less than an hour |
   (Where the grammar after a preposition needs the oblique dual — «بعد ثانيتين», «خلال دقيقتين» — the screen key
   carries its own ICU block instead of `unit.*`, as in `auth.forgot.resend_in`.)
7. Dates: "12 جمادى الآخرة 1448 · 03 ديسمبر 2026" per user preference (design-system §4). In the **Arabic UI the
   Gregorian month name is Arabic** (Intl `ar-SA-u-ca-gregory`, e.g. «03 ديسمبر 2026»); in the English UI
   "03 Dec 2026". Times: 12 h with ص/م in Arabic, AM/PM in English (lowercase "am/pm" from `en-GB` is fine);
   tenant timezone, shown with the date when the event is not today.
8. Identifiers, emails, codes, IPs, permission codes, URLs: always LTR-isolated (`<bdi dir="ltr">`).
9. **No hard-coded names.** The product name is `{product}` (from `app.productName` config — CONSTRAINTS rules
   30–31). A source/connector system is `{source}` (the connector's display name from the connector registry —
   connectors are pluggable, extensibility.md). Neither ever appears as literal text in a copy key.

## 5. Terminology (one word per concept — use these, nowhere else)
| Concept | Arabic | English | Do not use |
|---------|--------|---------|------------|
| Tenant (as the user sees it) | الشركة | Company | المستأجر، العميل |
| Legal entity | الكيان النظامي | Legal entity | الفرع (a branch is something else) |
| User | المستخدم | User | العضو |
| Role | الدور | Role | الصلاحية (that is a permission) |
| Permission | الصلاحية | Permission | |
| Data scope ALL / ORG_UNIT / TEAM / SELF | كل الشركة / وحدته التنظيمية / فريقه / نفسه فقط | Whole company / Own org unit / Own team / Self only | |
| Owner (role) | مالك الحساب | Account owner | المدير العام |
| HR_ADMIN / HR_OFFICER / MANAGER / EMPLOYEE | مدير الموارد البشرية / أخصائي موارد بشرية / مدير مباشر / موظف | HR admin / HR officer / Manager / Employee | |
| MFA | التحقق بخطوتين | Two-step verification | المصادقة متعددة العوامل (too technical for the UI; fine in docs) |
| Authenticator app | تطبيق المصادقة | Authenticator app | |
| One-time code (TOTP) | رمز التحقق | Verification code | OTP |
| Recovery code | رمز الاسترداد | Recovery code | رمز احتياطي |
| Session | جلسة | Session | |
| Audit log | سجل التدقيق | Audit log | سجل الأحداث |
| Setting | إعداد | Setting | |
| Monthly attendance sheet | كشف الحضور الشهري («تأكيد» الكشف) | Monthly attendance sheet (confirm) | ملخص الحضور؛ «اعتماد» (that is the approvals chain) |
| Request | طلب | Request | معاملة |
| Request type | نوع الطلب | Request type | |
| Approval chain | مسار الموافقات | Approval path | سلسلة |
| Approval step | خطوة | Step | مرحلة |
| Approver | المعتمِد | Approver | |
| Delegation | تفويض | Delegation | إنابة |
| SLA | المدة المحددة | Time limit | SLA |
| Data-subject request | طلب صاحب البيانات | Data-subject request | |
| Legal hold | تجميد نظامي | Legal hold | |
| Retention rule | قاعدة الاحتفاظ | Retention rule | |
| Consent | موافقة (on personal data) | Consent | |
| Sub-processor | معالج فرعي | Sub-processor | |
| Security incident | حادثة أمنية | Security incident | اختراق (only when confirmed) |
| Mirrored from a source system | من {source} (للعرض فقط) | From {source} (view only) | a literal system name |

Request status (approvals-engine §5) · decision (§3):
| Code | Arabic | English |
|------|--------|---------|
| SUBMITTED | مُرسَل | Submitted |
| IN_APPROVAL | قيد الموافقة | In approval |
| APPROVED | معتمَد | Approved |
| REJECTED | مرفوض | Rejected |
| RETURNED | مُعاد للتعديل | Returned for changes |
| CANCELLED | ملغى | Cancelled |
| decision APPROVE / REJECT / RETURN / DELEGATE / SKIP | اعتماد / رفض / إعادة للتعديل / تفويض / تخطٍّ | Approve / Reject / Return / Delegate / Skip |
| timeout ESCALATE / AUTO_SKIP / DELEGATE | تصعيد / تخطٍّ تلقائي / تحويل للمفوَّض | Escalate / Skip automatically / Send to delegate |

## 6. Accessibility baseline (WCAG 2.2 AA — applies to every screen; screens list only extras)
- Keyboard: every action reachable; visible focus ring ≥ 3:1 (1.4.11, 2.4.7); focus never hidden under a
  sticky header/footer (2.4.11). Dialogs trap focus, `Esc` closes non-destructive ones, focus returns to the opener.
- Labels: every input has a visible `<label>`; accessible name contains the visible text (2.5.3). Placeholder is never the label.
- Status is never color alone: badges = text (+ icon). Toasts `role="status"`, blocking errors `role="alert"`.
- Targets ≥ 24×24 CSS px (2.5.8); 44 px on touch layouts (design-system §1).
- Reflow at 320 CSS px (1.4.10): tables become stacked cards or scroll inside their own region with a visible scrollbar and a caption.
- Authentication (3.3.8): paste allowed, password managers work (`autocomplete` set), no puzzles.
- Redundant entry (3.3.7): never ask for the same data twice in one flow.
- Consistent help (3.2.6): `shell.help` "مساعدة / Help" link in the same place (top bar, before the bell) on every
  screen, also on the sign-in pages (footer). Target: route `/help` → the user guide (`docs/user-guide/**`, not
  written yet). Until it exists `/help` shows a page with `shell.help.soon` and the support contact (Q9).
  | Key | Arabic | English |
  |-----|--------|---------|
  | shell.help | مساعدة | Help |
  | shell.help.soon | دليل الاستخدام قيد الإعداد. للمساعدة الآن، تواصل مع فريق الدعم. | The user guide is being prepared. For help now, contact support. |
- Menus: **never a disabled menu item with a tooltip** that carries a reason (Radix skips disabled items for keyboard
  focus; tooltips need hover/focus). Keep the item enabled and explain in a dialog (pattern: 02 §1 delete entity).
- Timing (2.2.1): any time limit is announced and can be extended (session idle warning).
- `lang` and `dir` on `<html>` follow the UI language; mixed-direction fragments use `<bdi>`.
- Motion respects `prefers-reduced-motion` (design-system §2).

## 7. Open questions for the whole folder (answers go back into the files)
| # | Question | To | Default used until answered |
|---|----------|----|-----------------------------|
| Q1 | Locked account: generic message (no enumeration) vs. explicit "locked for 15 minutes" | claude-security | Generic message; the 15-min hint is in the generic text |
| Q2 | Should an OWNER be able to require MFA for every role (policy) in v1? Spec §7 lists "MFA policy" without values | claude-orch | Options: "مالك الحساب ومدير الموارد البشرية (إلزامي)" (fixed floor) + "كل المستخدمين" |
| Q3 | Password policy values (min length etc.) are not in the spec | claude-security | Min 12 chars, no composition rules, check against breached list (NIST 800-63B style); shown as a live checklist |
| Q4 | Audit log export (CSV) — useful to auditors, not in spec | claude-orch | Not designed; candidate for IDEAS.md |
| Q5 | Time format 12 h (ص/م) vs 24 h — preference or fixed? | Owner (via orch) | 12 h, ص/م |
| Q6 | Is viewing the audit log (and revealing hidden before/after values) itself audited? | claude-security | Revealing a hidden value: yes (design-system §4 "reveal = permission + audit"); plain viewing: no notice designed |
| Q7 | Does a password CHANGE (not reset) also end the user's other sessions? | claude-security | Yes — other sessions end **in every company** (T-0040 AC-R4); current stays (03 §2). Open: does the current one end too? |
| Q8 | Can the last active OWNER be deactivated / demoted? | claude-backend | No — UI shows `users.last_owner_blocked` (02 §2) |
| Q9 | `/help` target before the user guide exists — which support contact (email / in-app form)? | claude-orch | `shell.help.soon` + a support email from config (never hard-coded) |
| Q10 | MFA re-auth = password + current factor (T-0040 AC-M5) — **aligned in v0.2** (03 §3). Open: may a recovery-code sign-in < 5 min ago count as the factor (saves a code on the lost-phone path)? | claude-security | No — ask for a second recovery code |
| Q11 | MFA-setup contract: return the `otpauth://` URI + base32 key; web renders QR client-side | claude-backend | As stated (01 §5) |

Decided in v0.2 (no longer open): deactivate = membership in this company only (02 §2, T-0040 AC-U1); company
admins get no reset-MFA/password/email action (02 §2); sessions list + "sign out everywhere" span all companies
(03 §4, AC-S7); no geo-IP city in sessions (03 §4, TM-24); Arabic month names in the Arabic UI (§4 rule 7).

## 8. Changelog
- 2026-12-22 — spec 18 (card T-0242 W2 + W1/W3 follow-ups), self check-in/out: punch card, refusals, privacy notice, punch-place settings, phone binding.
- 2026-12-17 — spec 16 (card T-0150, part 0), paying the month; build-ready in six slices.
- 2026-12-15 — spec 14 (card T-0168), payroll slice 1; spec only, the build waits for the Owner's yes.
- 2026-12-15 — spec 15, monthly attendance sheet (T-0149). Number 14 (T-0168) is on its own branch.
- 2026-12-12 — wave-1 parity specs 06–10 (cards T-0143…T-0147, build-ready): roles & permissions editor (replaces
  02 §3), shifts & roster, settings hub (extends 02 §4), violations employee + HR side, request designer (extends 05).
  Each file lists what exists in the API, the exact gaps, new permission codes, decisions for orch and acceptance checks.
- v0.2 (2026-12-08) — PR #14 review fixes. claude-web: `{product}`/`{source}` instead of literal names
  (`approvals.source.jisr` → `approvals.source.mirrored`); plural forms for every count + `unit.*` keys +
  `users.result_count`; no verbs gendered by a name; delete-entity = enabled item + explanatory dialog; `shell.help`;
  Arabic month names. claude-qa: membership-only deactivate copy + read-only identity fields; MFA re-auth with
  current factor; sessions across all companies; no geo-IP city; lost-phone path via recovery code.
  Also: sign-in email change and "no recovery codes left" now point to platform support, not the company admin (TM-29).
- v0.1 (2026-12-08) — first draft (T-0039).
