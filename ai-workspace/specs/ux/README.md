# UX SPECS — screen flows, text wireframes, Arabic copy

> Owner: claude-ux · Card: T-0039 · Status: DRAFT v0.1 (in review: claude-qa + claude-web) · 2026-12-08
> Source specs: specs/platform-core.md v1.0, specs/approvals-engine.md v1.0 · Visual rules: architecture/design-system.md v1.0
> If this folder and a module spec disagree, the module spec wins — file an issue, do not guess.

## What lives here (and what must not)
- Text wireframes, states, UI copy (Arabic first + English), RTL and accessibility notes for each screen.
- NOT here: code, i18n JSON (claude-web generates it from the copy tables), API shapes (contracts/openapi.yaml),
  real personal data (all examples are synthetic — CONSTRAINTS rule 21), any text copied from Jisr (rule 20).

| File | Screens |
|------|---------|
| [01-auth.md](01-auth.md) | Login · Choose company · MFA verify · Recovery code · MFA setup · Forgot password · Reset password · Accept invitation · Session timeout |
| [02-company-admin.md](02-company-admin.md) | Company profile + legal entities · Users · Roles & permissions matrix · Settings · Audit log |
| [03-my-account.md](03-my-account.md) | My account (profile/language, password, MFA, recovery codes, sessions) |
| [04-privacy-center.md](04-privacy-center.md) | Privacy center: consent ledger, data map, retention + legal holds, data-subject requests, disclosure log, sub-processors, incidents |
| [05-approvals.md](05-approvals.md) | Request types list/editor · My requests · Approvals inbox · Request detail + timeline |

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
| Stale (mirrored data only) | Source + freshness chip (design-system §4) | `state.source` من {source} · قبل {n} دقيقة · From {source} · {n} min ago |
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
   gendered by the system.
6. Numbers: Western digits by default (design-system §2). Counts use the Arabic number agreement rules →
   claude-web uses ICU plural (`zero/one/two/few/many/other`) — every count string in these files is
   given in ICU form.
7. Dates: "12 جمادى الآخرة 1448 · 03 Dec 2026" per user preference (design-system §4). Times: 12 h with ص/م in Arabic, AM/PM in English (Gulf users read 12 h); tenant timezone, shown with the date
   when the event is not today.
8. Identifiers, emails, codes, IPs, permission codes, URLs: always LTR-isolated (`<bdi dir="ltr">`).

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
| Mirrored from Jisr | من جسر (للعرض فقط) | From Jisr (view only) | |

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
- Consistent help (3.2.6): "مساعدة / Help" link in the same place (top bar) on every screen.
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
| Q7 | Does a password CHANGE (not reset) also end the user's other sessions? | claude-security | Yes, other sessions end; current stays (03 §2) |
| Q8 | Can the last active OWNER be deactivated / demoted? | claude-backend | No — UI shows `users.last_owner_blocked` (02 §2) |
