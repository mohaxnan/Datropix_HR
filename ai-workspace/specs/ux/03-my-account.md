# 03 — My account

> Card T-0039 · Source: specs/platform-core.md §4 ("password, MFA, recovery codes, language"), §5, §10 · Conventions: README.md
> Every signed-in user reaches it from the avatar menu (top bar, inline-end) → «حسابي». Own data only, so no
> Denied state for the page itself; actions may be blocked by policy (shown inline).

Sections on one page with an in-page nav (anchors), in this order:
```
┌ حسابي ─────────────────────────────────────────────────────────────────────┐
│ ┌ أقسام ─────────┐ ┌ 1 الملف والتفضيلات ───────────────────────────────┐ │
│ │ الملف والتفضيلات│ │ الاسم (عربي) ⟨…⟩  الاسم (إنجليزي) ⟨…⟩              │ │
│ │ كلمة المرور    │ │ البريد: user@example.com (للعرض فقط — عبر الدعم)   │ │
│ │ التحقق بخطوتين │ │ لغة الواجهة: (•) العربية ( ) English                │ │
│ │ الجلسات        │ │ عرض التاريخ: ( ) الهجري أولاً (•) حسب إعداد الشركة … │ │
│ └────────────────┘ │ [ حفظ ]                                            │ │
│                    ├ 2 كلمة المرور ─────────────────────────────────────┤ │
│                    │ آخر تغيير: قبل 3 أشهر          [ تغيير كلمة المرور ] │ │
│                    ├ 3 التحقق بخطوتين ───────────────────────────────────┤ │
│                    │ ● مفعّل منذ 01 نوفمبر 2026                           │ │
│                    │ رموز الاسترداد: بقي 8 من 10   [ إنشاء رموز جديدة ]  │ │
│                    │ [ نقل إلى جوال جديد ]  [ إيقاف ] (hidden if required) │ │
│                    ├ 4 الجلسات وآخر الدخول ──────────────────────────────┤ │
│                    │ هذا الجهاز · Chrome على Windows · شركة تجريبية · الآن │ │
│                    │ Safari على iPhone · شركة تجريبية 2 · قبل يومين [ إنهاء ] │ │
│                    │ [ تسجيل الخروج من كل الأجهزة والشركات الأخرى ]      │ │
│                    │ آخر محاولات الدخول: ✓ اليوم 9:12 ص · ✕ أمس 11:02 م  │ │
│                    └────────────────────────────────────────────────────┘ │
└──────────────────────────────────────────────────────────────────────────────┘
```

## 1. Profile & preferences
- Email is read-only here. The sign-in email is a global identity field: a company admin can NOT change it
  either (T-0040 TM-29 / AC-U1 — one identity may belong to several companies). v1 path = platform support
  (break-glass, verified out of band). Language change applies immediately (no reload of data), `lang`/`dir` swap on `<html>`.
- Date display: "حسب إعداد الشركة (الافتراضي)" + the three options of Settings §4.

## 2. Change password (dialog)
Fields: current password · new password (+ policy checklist as 01 §7) · confirm. After success: every other
session of this user ends **in every company** (identity is global — T-0040 TM-39 / AC-R4), this session stays
(Q7 default; claude-security may end this one too — then the success copy becomes `auth.login.reset_done`).

## 3. Two-step verification
- Off → [تفعيل] → 01-auth §5 flow (re-auth: password only — there is no factor yet).
- On → recovery codes left (count only, codes are never shown again) · [إنشاء رموز جديدة] (MFA re-auth, then
  shows 10 new codes like 01 §5 step 3; old codes stop working) · [نقل إلى جوال جديد] (MFA re-auth, then
  01 §5 steps 1–2) · [إيقاف] only if the role does not require MFA (spec §5: OWNER/HR_ADMIN mandatory).
- **MFA re-auth** (T-0040 AC-M5) = a two-step dialog: current password, then the current factor — a code from
  the authenticator app OR one recovery code (link `account.reauth.use_recovery` swaps the field, same as 01 §4).
  Valid ≤ 5 min. After the change: other sessions in every company end, the action is audited, the user gets an
  email (`account.mfa.changed_email_note` shown in the success toast).
- **Lost phone** (`auth.recovery.used` points here): sign in with password + one recovery code (01 §4) →
  My account → [نقل إلى جوال جديد] → re-auth with password + a second recovery code → set up the new app
  (01 §5 steps 1–3, which also issues 10 fresh codes). Buildable with no access to the old phone. If no recovery
  codes are left: no self-service path — `account.mfa.no_codes_help` (platform support, verified out of band).
- A company admin can NOT reset or turn off another user's MFA or password (T-0040 TM-29 / AC-U1) — see 02 §2.
- Every change audited (spec §10 "MFA changes") + toast.

## 4. Sessions & recent sign-ins
- Active sessions of this account **in all companies** (identity is global; each session is bound to one company,
  so each row shows the company name): browser + OS (coarse, from the user agent), signed-in time, last active.
  **No location / city** — that would need a geo-IP vendor (PDPL processing + extra personal data; T-0040 TM-24
  says "coarse UA"). [إنهاء] per session; [تسجيل الخروج من كل الأجهزة والشركات الأخرى] ends every session except
  this one, in every company (T-0040 AC-S7). The button label says "and companies" on purpose — a user who lost a
  laptop must know sessions in another company are ended too.
- Last 10 sign-in attempts for this account (success/failed, time, company if chosen). A failed attempt the user doesn't recognise →
  link `account.signins.not_me` → change password.

| State | Behavior |
|-------|----------|
| Loading | Each section has its own skeleton (sections load independently) |
| Empty | Sessions: always ≥1 (this one). Sign-ins: `account.signins.empty` |
| Error | Per section pattern; one failing section doesn't block the others |
| Denied | N/A for the page. Disabling MFA when required → button hidden + note `account.mfa.required_note` |
| Re-auth | Password only: turn MFA on, end all other sessions. Password + current factor (MFA re-auth, §3): new codes, move phone, turn MFA off |

| Key | Arabic | English |
|-----|--------|---------|
| account.title | حسابي | My account |
| account.nav.profile / password / mfa / sessions | الملف والتفضيلات / كلمة المرور / التحقق بخطوتين / الجلسات | Profile & preferences / Password / Two-step verification / Sessions |
| account.email_readonly | لتغيير بريد الدخول، تواصل مع فريق الدعم. | To change your sign-in email, contact support. |
| account.calendar.company_default | حسب إعداد الشركة ({value}) | Company default ({value}) |
| account.password.last_changed | آخر تغيير: {when} | Last changed {when} |
| account.password.change | تغيير كلمة المرور | Change password |
| auth.field.current_password | كلمة المرور الحالية | Current password |
| account.password.changed | تم تغيير كلمة المرور، وتم تسجيل خروجك من الأجهزة الأخرى في كل الشركات. | Password changed. You've been signed out on your other devices, in every company. |
| account.password.wrong_current | كلمة المرور الحالية غير صحيحة. | Your current password is incorrect. |
| account.mfa.on_since | مفعّل منذ {date} | On since {date} |
| account.mfa.off | غير مفعّل. ننصح بتفعيله لحماية حسابك. | Off. We recommend turning it on to protect your account. |
| account.mfa.enable | تفعيل | Turn on |
| account.mfa.codes_left | رموز الاسترداد: بقي {count} من 10 | Recovery codes: {count} of 10 left |
| account.mfa.changed_email_note | أرسلنا إلى بريدك إشعاراً بهذا التغيير. | We've emailed you about this change. |
| account.mfa.no_codes_help | لا توجد رموز استرداد متبقية. لاستعادة الدخول، تواصل مع فريق الدعم وسنتحقق من هويتك. | No recovery codes left. To get back in, contact support and we'll verify your identity. |
| account.mfa.codes_low | بقي لديك رمزا استرداد أو أقل. أنشئ رموزاً جديدة. | You have two or fewer recovery codes left. Create new ones. |
| account.mfa.regenerate | إنشاء رموز جديدة | Create new codes |
| account.mfa.regenerate_warn | الرموز الحالية ستتوقف عن العمل فوراً. | Your current codes will stop working immediately. |
| account.mfa.move | نقل إلى جوال جديد | Move to a new phone |
| account.mfa.disable | إيقاف التحقق بخطوتين | Turn off two-step verification |
| account.mfa.required_note | دورك يتطلب التحقق بخطوتين، لذلك لا يمكن إيقافه. | Your role requires two-step verification, so it can't be turned off. |
| account.reauth.title | أكّد هويتك | Confirm it's you |
| account.reauth.body | لحماية حسابك، أدخل كلمة المرور الحالية قبل هذا الإجراء. | To protect your account, enter your current password before this action. |
| account.reauth.factor_body | الخطوة الثانية: أدخل رمز التحقق من تطبيق المصادقة. | Step 2: enter the verification code from your authenticator app. |
| account.reauth.use_recovery | استخدام رمز استرداد بدلاً من ذلك | Use a recovery code instead |
| account.sessions.this_device | هذا الجهاز | This device |
| account.sessions.device | {browser} على {os} | {browser} on {os} |
| account.sessions.row | {device} · {company} · آخر نشاط {when} | {device} · {company} · Last active {when} |
| account.sessions.end | إنهاء الجلسة | End session |
| account.sessions.end_all | تسجيل الخروج من كل الأجهزة والشركات الأخرى | Sign out everywhere else (all devices and companies) |
| account.sessions.end_all_confirm | سيتم إنهاء كل جلساتك ما عدا هذه الجلسة، في كل الشركات التي تنتمي إليها. | Every session except this one will end, in every company you belong to. |
| account.signins.title | آخر محاولات الدخول | Recent sign-in attempts |
| account.signins.success / failed | دخول ناجح / محاولة فاشلة | Successful / Failed |
| account.signins.not_me | لا تعرف هذه المحاولة؟ غيّر كلمة المرور الآن | Don't recognise this? Change your password now |
| account.signins.empty | لا توجد محاولات دخول مسجلة بعد. | No sign-in attempts recorded yet. |

RTL: `{company}` may be Latin → `<bdi>`. Browser/OS names LTR-isolated inside the Arabic sentence (`<bdi>`); success/fail = icon + text.
A11y: in-page nav is a `<nav aria-label="أقسام الحساب">` with `aria-current` on the section in view; each
section is a `<section>` with `<h2>`; "End session" buttons include the device in their accessible name
("إنهاء جلسة Safari على iPhone").
