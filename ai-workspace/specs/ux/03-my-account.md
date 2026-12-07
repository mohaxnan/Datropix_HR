# 03 — My account

> Card T-0039 · Source: specs/platform-core.md §4 ("password, MFA, recovery codes, language"), §5, §10 · Conventions: README.md
> Every signed-in user reaches it from the avatar menu (top bar, inline-end) → «حسابي». Own data only, so no
> Denied state for the page itself; actions may be blocked by policy (shown inline).

Sections on one page with an in-page nav (anchors), in this order:
```
┌ حسابي ─────────────────────────────────────────────────────────────────────┐
│ ┌ أقسام ─────────┐ ┌ 1 الملف والتفضيلات ───────────────────────────────┐ │
│ │ الملف والتفضيلات│ │ الاسم (عربي) ⟨…⟩  الاسم (إنجليزي) ⟨…⟩              │ │
│ │ كلمة المرور    │ │ البريد: user@example.com (للعرض — يغيّره المسؤول)   │ │
│ │ التحقق بخطوتين │ │ لغة الواجهة: (•) العربية ( ) English                │ │
│ │ الجلسات        │ │ عرض التاريخ: ( ) الهجري أولاً (•) حسب إعداد الشركة … │ │
│ └────────────────┘ │ [ حفظ ]                                            │ │
│                    ├ 2 كلمة المرور ─────────────────────────────────────┤ │
│                    │ آخر تغيير: قبل 3 أشهر          [ تغيير كلمة المرور ] │ │
│                    ├ 3 التحقق بخطوتين ───────────────────────────────────┤ │
│                    │ ● مفعّل منذ 01 Nov 2026                              │ │
│                    │ رموز الاسترداد: بقي 8 من 10   [ إنشاء رموز جديدة ]  │ │
│                    │ [ نقل إلى جوال جديد ]  [ إيقاف ] (hidden if required) │ │
│                    ├ 4 الجلسات وآخر الدخول ──────────────────────────────┤ │
│                    │ هذا الجهاز · Chrome على Windows · الرياض · الآن      │ │
│                    │ Safari على iPhone · قبل يومين        [ إنهاء ]       │ │
│                    │ [ تسجيل الخروج من كل الأجهزة الأخرى ]               │ │
│                    │ آخر محاولات الدخول: ✓ اليوم 9:12 ص · ✕ أمس 11:02 م  │ │
│                    └────────────────────────────────────────────────────┘ │
└──────────────────────────────────────────────────────────────────────────────┘
```

## 1. Profile & preferences
- Email is read-only here (changing the sign-in email is an admin action — avoids account takeover via a
  hijacked session). Language change applies immediately (no reload of data), `lang`/`dir` swap on `<html>`.
- Date display: "حسب إعداد الشركة (الافتراضي)" + the three options of Settings §4.

## 2. Change password (dialog)
Fields: current password · new password (+ policy checklist as 01 §7) · confirm. After success: other sessions
are ended (same rule as reset — spec §5 kills sessions on reset; applying it to change is the safe default,
claude-security to confirm Q7), this session stays.

## 3. Two-step verification
- Off → [تفعيل] → 01-auth §5 flow.
- On → recovery codes left (count only, codes are never shown again) · [إنشاء رموز جديدة] (re-auth: current
  password, then shows 10 new codes like 01 §5 step 3; old codes stop working) · [نقل إلى جوال جديد] (re-auth,
  then 01 §5 steps 1–2) · [إيقاف] only if the role does not require MFA (spec §5: OWNER/HR_ADMIN mandatory).
- Every change audited (spec §10 "MFA changes") + toast.

## 4. Sessions & recent sign-ins
- Active sessions of THIS company (session bound to one tenant): device/browser (from user agent), approximate city
  (from IP, if available — else omit), last active. [إنهاء] per session, [تسجيل الخروج من كل الأجهزة الأخرى].
- Last 10 sign-in attempts for this account (success/failed, time). A failed attempt the user doesn't recognise →
  link `account.signins.not_me` → change password.

| State | Behavior |
|-------|----------|
| Loading | Each section has its own skeleton (sections load independently) |
| Empty | Sessions: always ≥1 (this one). Sign-ins: `account.signins.empty` |
| Error | Per section pattern; one failing section doesn't block the others |
| Denied | N/A for the page. Disabling MFA when required → button hidden + note `account.mfa.required_note` |
| Re-auth | Sensitive actions (new codes, move phone, disable MFA, end all sessions) ask for the current password in a dialog first |

| Key | Arabic | English |
|-----|--------|---------|
| account.title | حسابي | My account |
| account.nav.profile / password / mfa / sessions | الملف والتفضيلات / كلمة المرور / التحقق بخطوتين / الجلسات | Profile & preferences / Password / Two-step verification / Sessions |
| account.email_readonly | لتغيير البريد، تواصل مع مسؤول شركتك. | To change your email, contact your company's administrator. |
| account.calendar.company_default | حسب إعداد الشركة ({value}) | Company default ({value}) |
| account.password.last_changed | آخر تغيير: {when} | Last changed {when} |
| account.password.change | تغيير كلمة المرور | Change password |
| auth.field.current_password | كلمة المرور الحالية | Current password |
| account.password.changed | تم تغيير كلمة المرور، وتم تسجيل خروجك من الأجهزة الأخرى. | Password changed. You've been signed out on your other devices. |
| account.password.wrong_current | كلمة المرور الحالية غير صحيحة. | Your current password is incorrect. |
| account.mfa.on_since | مفعّل منذ {date} | On since {date} |
| account.mfa.off | غير مفعّل. ننصح بتفعيله لحماية حسابك. | Off. We recommend turning it on to protect your account. |
| account.mfa.enable | تفعيل | Turn on |
| account.mfa.codes_left | رموز الاسترداد: بقي {count} من 10 | Recovery codes: {count} of 10 left |
| account.mfa.codes_low | بقي لديك رمزا استرداد أو أقل. أنشئ رموزاً جديدة. | You have two or fewer recovery codes left. Create new ones. |
| account.mfa.regenerate | إنشاء رموز جديدة | Create new codes |
| account.mfa.regenerate_warn | الرموز الحالية ستتوقف عن العمل فوراً. | Your current codes will stop working immediately. |
| account.mfa.move | نقل إلى جوال جديد | Move to a new phone |
| account.mfa.disable | إيقاف التحقق بخطوتين | Turn off two-step verification |
| account.mfa.required_note | دورك يتطلب التحقق بخطوتين، لذلك لا يمكن إيقافه. | Your role requires two-step verification, so it can't be turned off. |
| account.reauth.title | أكّد هويتك | Confirm it's you |
| account.reauth.body | لحماية حسابك، أدخل كلمة المرور الحالية قبل هذا الإجراء. | To protect your account, enter your current password before this action. |
| account.sessions.this_device | هذا الجهاز | This device |
| account.sessions.device | {browser} على {os} | {browser} on {os} |
| account.sessions.end | إنهاء الجلسة | End session |
| account.sessions.end_all | تسجيل الخروج من كل الأجهزة الأخرى | Sign out of all other devices |
| account.signins.title | آخر محاولات الدخول | Recent sign-in attempts |
| account.signins.success / failed | دخول ناجح / محاولة فاشلة | Successful / Failed |
| account.signins.not_me | لا تعرف هذه المحاولة؟ غيّر كلمة المرور الآن | Don't recognise this? Change your password now |
| account.signins.empty | لا توجد محاولات دخول مسجلة بعد. | No sign-in attempts recorded yet. |

RTL: browser/OS names LTR-isolated inside the Arabic sentence (`<bdi>`); success/fail = icon + text.
A11y: in-page nav is a `<nav aria-label="أقسام الحساب">` with `aria-current` on the section in view; each
section is a `<section>` with `<h2>`; "End session" buttons include the device in their accessible name
("إنهاء جلسة Safari على iPhone").
