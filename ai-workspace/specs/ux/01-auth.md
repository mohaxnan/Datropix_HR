# 01 — Sign-in, two-step verification, password reset, invitation

> Card T-0039 · Source: specs/platform-core.md §4, §5, §6, §10 · Conventions: README.md
> Spec numbers used here: lockout after **5** failed attempts for **15 min** · invite link expires in **48 h** ·
> idle timeout **30 min**, absolute **12 h** · **10** recovery codes, shown once · MFA mandatory for OWNER + HR_ADMIN ·
> password reset ends all sessions · session bound to one company.

## Flow map
```
            ┌──────────────┐  wrong (generic error)
 /login ──▶ │ 1 Login      │──────────────┐
            └──────┬───────┘              │ 5th failure → same generic msg (15-min lock, audited)
                   │ ok                   ▼
                   ├─ MFA set up? ── no + role needs MFA ─▶ 5 MFA setup ─▶ (recovery codes) ─┐
                   │        yes                                                              │
                   ▼                                                                         │
            ┌──────────────┐  "use a recovery code" ┌──────────────┐                         │
            │ 3 MFA verify │───────────────────────▶│ 4 Recovery   │                         │
            └──────┬───────┘                        └──────┬───────┘                         │
                   ▼ ok                                    ▼ ok                              │
            more than one company? ── yes ─▶ 2 Choose company ─┐                            │
                   │ no                                        ▼                            │
                   └──────────────────────────────────▶  Home (shell) ◀─────────────────────┘

 /forgot ─▶ 6 Forgot (always same answer) ─▶ email ─▶ /reset?token ─▶ 7 Reset ─▶ all sessions ended ─▶ 1 Login
 invite email ─▶ /invite?token ─▶ 8 Accept invitation (set password) ─▶ 5 MFA setup (if role needs it) ─▶ Home
 any page, idle 28 min ─▶ 9 Session timeout warning ─▶ (stay) or ─▶ signed out ─▶ 1 Login (return URL kept)
```

Shared layout for screens 1–8 (no app shell, not signed in):
```
┌────────────────────────────────────────────────────────────┐
│                                         العربية | English  │
│                      [ شعار المنتج ]                       │
│            ┌──────────────────────────────────┐            │
│            │  عنوان الشاشة (h1)               │            │
│            │  سطر توضيحي                       │            │
│            │  …النموذج…                        │            │
│            └──────────────────────────────────┘            │
│        الخصوصية · المساعدة                                 │
└────────────────────────────────────────────────────────────┘
```
- Card max-width ~400 px, centered; full-width under 480 px. Language switch top inline-end, keeps the current step.
- Product logo, not the tenant logo (the tenant is unknown before sign-in).
- No denied state on 1–8: they are public. Their "error" covers network/server failures.

---

## 1. Login — `/login`
```
┌ تسجيل الدخول ─────────────────────────────┐
│ ⟨ البريد الإلكتروني                     ⟩ │
│ ⟨ كلمة المرور                     👁    ⟩ │
│                       نسيت كلمة المرور؟   │
│ [            تسجيل الدخول            ]    │
│ ┌!┐ تعذّر تسجيل الدخول…   (only on error)  │
└───────────────────────────────────────────┘
```
| State | Behavior |
|-------|----------|
| Loading | Submit button busy ("جارٍ الدخول…"), fields read-only. No skeleton (form is static) |
| Empty | N/A (form) |
| Error — credentials / locked | ONE generic message for wrong email, wrong password, unknown user and locked account (no enumeration — README Q1). Password field cleared, email kept, focus to the alert |
| Error — server/network | `state.error` pattern with reference code; fields kept |
| Denied | N/A (public) |
| Return URL | After sign-in, go back to the page that triggered sign-in (same origin only) |

| Key | Arabic | English |
|-----|--------|---------|
| auth.login.title | تسجيل الدخول | Sign in |
| auth.login.subtitle | ادخل بحساب شركتك. | Sign in with your company account. |
| auth.field.email | البريد الإلكتروني | Email |
| auth.field.password | كلمة المرور | Password |
| auth.password.show / hide | إظهار كلمة المرور / إخفاء كلمة المرور | Show password / Hide password |
| auth.login.forgot | نسيت كلمة المرور؟ | Forgot your password? |
| auth.login.submit | تسجيل الدخول | Sign in |
| auth.login.submitting | جارٍ الدخول… | Signing in… |
| auth.login.error | تعذّر تسجيل الدخول. تأكّد من البريد وكلمة المرور. إذا تكررت المحاولات الخاطئة، انتظر 15 دقيقة ثم حاول مرة أخرى. | We couldn't sign you in. Check your email and password. After several wrong attempts, wait 15 minutes and try again. |
| auth.validation.email_required | أدخل البريد الإلكتروني. | Enter your email. |
| auth.validation.email_format | صيغة البريد غير صحيحة، مثال: name@example.com | That email doesn't look right — for example name@example.com |
| auth.validation.password_required | أدخل كلمة المرور. | Enter your password. |
| auth.login.reset_done | تم تغيير كلمة المرور وإنهاء كل الجلسات. ادخل بكلمة المرور الجديدة. | Your password was changed and all sessions were ended. Sign in with your new password. |
| auth.login.signed_out_idle | انتهت جلستك بسبب عدم النشاط. ادخل مرة أخرى لتكمل من حيث توقفت. | You were signed out after a period of inactivity. Sign in to continue where you left off. |

RTL notes: email input `dir="ltr"` (an address is always Latin; typing feels natural) with the label still at
inline-start of the RTL form; password input `dir="ltr"`. Eye toggle sits at the END of the input's own LTR
direction (visual right in both languages — which is the page's inline-start in RTL), with matching padding, so it
never overlaps the first typed character (LTR text starts at the visual left). Placeholder-free (label is above the field).
A11y: `autocomplete="username"` on email (type=email), `autocomplete="current-password"`; paste allowed; eye
toggle is a `<button>` with `aria-pressed` and the show/hide label; error alert `role="alert"` and receives focus;
caps-lock hint `auth.capslock` "زر الأحرف الكبيرة (Caps Lock) مفعّل" · "Caps Lock is on" as polite live text.

## 2. Choose company — `/choose-company` (only if the user has ≥ 2 active memberships)
```
┌ اختر الشركة ───────────────────────────────┐
│ لديك حساب في أكثر من شركة. اختر واحدة.    │
│ ┌ (شعار) شركة تجريبية أ          › ┐       │
│ ┌ (شعار) شركة تجريبية ب          › ┐       │
│ [ تسجيل الخروج ]                            │
└────────────────────────────────────────────┘
```
States: Loading = 2 skeleton rows · Empty = cannot happen (screen skipped with 1 membership); 0 active memberships →
message `auth.company.none` · Error = pattern · Denied = N/A. Inactive memberships are not listed.

| Key | Arabic | English |
|-----|--------|---------|
| auth.company.title | اختر الشركة | Choose a company |
| auth.company.subtitle | لديك حساب في أكثر من شركة. اختر الشركة التي تريد العمل عليها الآن. | You have access to more than one company. Choose the one to work in now. |
| auth.company.none | لا يوجد لحسابك وصول نشط لأي شركة. تواصل مع مسؤول شركتك. | Your account has no active company access. Contact your company's administrator. |
| auth.signout | تسجيل الخروج | Sign out |

A11y: list of `<button>`s (one tab stop each), name = company name. RTL: chevron "›" mirrors (points to inline-end).

## 3. Two-step verification — `/verify`
```
┌ التحقق بخطوتين ────────────────────────────┐
│ أدخل الرمز المكوّن من 6 أرقام من تطبيق     │
│ المصادقة.                                  │
│ ⟨ رمز التحقق        ______ ⟩               │
│ [            تحقّق            ]             │
│ ليس معك الجوال؟ استخدم رمز استرداد         │
│ رجوع لتسجيل الدخول                         │
└────────────────────────────────────────────┘
```
| State | Behavior |
|-------|----------|
| Loading | Button busy "جارٍ التحقق…" |
| Error — wrong/expired code | Inline under field `auth.mfa.error`; field cleared and focused. Failures count toward the same lockout (spec §5) → after the limit, back to login with the generic message |
| Error — server | Pattern |
| Empty / Denied | N/A |
Auto-submit when 6 digits are entered? **No** — explicit button (predictable; screen readers announce the submit).

| Key | Arabic | English |
|-----|--------|---------|
| auth.mfa.title | التحقق بخطوتين | Two-step verification |
| auth.mfa.subtitle | أدخل الرمز المكوّن من 6 أرقام الظاهر في تطبيق المصادقة على جوالك. | Enter the 6-digit code from the authenticator app on your phone. |
| auth.field.code | رمز التحقق | Verification code |
| auth.mfa.submit | تحقّق | Verify |
| auth.mfa.error | الرمز غير صحيح أو انتهت صلاحيته. أدخل الرمز الحالي من التطبيق. | That code is wrong or has expired. Enter the current code from the app. |
| auth.mfa.use_recovery | ليس معك الجوال؟ استخدم رمز استرداد | Don't have your phone? Use a recovery code |
| auth.back_to_login | رجوع لتسجيل الدخول | Back to sign in |

A11y + RTL: ONE input, `inputmode="numeric"`, `autocomplete="one-time-code"`, `dir="ltr"`, `maxlength=6`,
spaces stripped on paste; label visible. No 6 separate boxes (screen-reader and paste problems).

## 4. Recovery code — `/verify/recovery`
Same layout. Field `auth.field.recovery` "رمز الاسترداد · Recovery code" (`dir="ltr"`, `autocomplete="off"`,
accepts with or without the dash, case-insensitive).
After success: banner on Home `auth.recovery.used` (spec: codes work once each).

| Key | Arabic | English |
|-----|--------|---------|
| auth.recovery.title | الدخول برمز استرداد | Sign in with a recovery code |
| auth.recovery.subtitle | أدخل أحد رموز الاسترداد التي حفظتها عند تفعيل التحقق بخطوتين. كل رمز يُستخدم مرة واحدة. | Enter one of the recovery codes you saved when you turned on two-step verification. Each code works once. |
| auth.recovery.error | الرمز غير صحيح أو سبق استخدامه. | That code is wrong or has already been used. |
| auth.recovery.used | استخدمت رمز استرداد. الرموز المتبقية: {count, plural, zero {لا يوجد} one {رمز واحد} two {رمزان} few {# رموز} many {# رمزاً} other {# رمز}}. إذا فقدت جوالك، اختر «نقل إلى جوال جديد» من «حسابي» (ستحتاج كلمة المرور ورمز استرداد آخر). | You used a recovery code. {count, plural, =0 {No codes} one {# code} other {# codes}} left. If you lost your phone, choose "Move to a new phone" in My account (you'll need your password and another recovery code). |
| auth.recovery.none_left | لا توجد لديك رموز استرداد صالحة. تواصل مع فريق الدعم وسنتحقق من هويتك. | You have no valid recovery codes left. Contact support and we'll verify your identity. |

Break-glass (spec §5) is a platform-support runbook procedure, not a screen; `auth.recovery.none_left` must not
promise anything beyond "contact". It points to support, NOT to the company's account owner: a company admin
can't reset another user's MFA (T-0040 TM-29 / AC-U1 — the identity may belong to other companies).

## 5. Set up two-step verification — `/mfa/setup` (also reached from My account)
Three steps, one page, progress shown as "الخطوة 1 من 3".
```
┌ تفعيل التحقق بخطوتين ─────────── الخطوة 1 من 3 ┐
│ 1) ثبّت تطبيق مصادقة على جوالك ثم امسح الرمز.  │
│     ┌─────────┐                                 │
│     │ QR code │   تعذّر المسح؟ اعرض المفتاح     │
│     └─────────┘   ⟨ ABCD EFGH IJKL … ⟩ [نسخ]   │
│ [ التالي ]                                      │
├─────────────────────────────────── الخطوة 2 من 3┤
│ 2) أدخل الرمز الظاهر في التطبيق للتأكد.         │
│ ⟨ رمز التحقق ______ ⟩     [ تأكيد ]            │
├─────────────────────────────────── الخطوة 3 من 3┤
│ 3) احفظ رموز الاسترداد. لن تظهر مرة أخرى.      │
│  ┌ 1. xxxx-xxxx   6. xxxx-xxxx ┐                │
│  │ …  (10 codes)               │                │
│  └─────────────────────────────┘                │
│  [ نسخ ] [ تنزيل ملف نصي ] [ طباعة ]            │
│  [x] حفظت الرموز في مكان آمن                    │
│  [ إنهاء ]  (disabled until the box is ticked)  │
└─────────────────────────────────────────────────┘
```
| State | Behavior |
|-------|----------|
| Loading | QR area skeleton (square) while the secret is generated. Contract need (claude-backend, MFA-setup endpoint): return the `otpauth://` URI + the base32 key; the web renders the QR client-side (README Q11) |
| Error — wrong confirm code | Inline `auth.mfa.error`, stay on step 2 |
| Error — server | Pattern; the secret is regenerated on retry (never reuse a shown secret after failure) |
| Leaving at step 3 without ticking | Confirm dialog `auth.mfa.setup.leave_warn` (codes are shown once) |
| Mandatory (OWNER/HR_ADMIN, first sign-in) | No "skip"; page title adds `auth.mfa.setup.required` |
| Denied | N/A (own account) |

| Key | Arabic | English |
|-----|--------|---------|
| auth.mfa.setup.title | تفعيل التحقق بخطوتين | Turn on two-step verification |
| auth.mfa.setup.required | دورك في الشركة يتطلب التحقق بخطوتين قبل المتابعة. | Your role requires two-step verification before you continue. |
| auth.mfa.setup.step | الخطوة {n} من 3 | Step {n} of 3 |
| auth.mfa.setup.scan | ثبّت تطبيق مصادقة على جوالك (مثل Microsoft Authenticator أو Google Authenticator)، ثم امسح هذا الرمز. | Install an authenticator app on your phone (such as Microsoft Authenticator or Google Authenticator), then scan this code. |
| auth.mfa.setup.qr_alt | رمز QR لإضافة حسابك إلى تطبيق المصادقة. إن تعذّر المسح، استخدم المفتاح المكتوب أسفله. | QR code to add your account to the authenticator app. If you can't scan it, use the written key below it. |
| auth.mfa.setup.show_key | تعذّر مسح الرمز؟ اعرض المفتاح | Can't scan? Show the key |
| auth.mfa.setup.key_label | مفتاح الإعداد | Setup key |
| auth.mfa.setup.confirm | أدخل الرمز الظاهر في التطبيق الآن للتأكد أن الإعداد تم. | Enter the code the app shows now to confirm the setup. |
| auth.mfa.setup.codes_title | احفظ رموز الاسترداد | Save your recovery codes |
| auth.mfa.setup.codes_body | إذا فقدت جوالك، يمكنك الدخول بأحد هذه الرموز العشرة. كل رمز يُستخدم مرة واحدة، ولن نعرضها لك مرة أخرى. | If you lose your phone, you can sign in with one of these ten codes. Each works once, and we won't show them again. |
| action.copy / download / print | نسخ / تنزيل ملف نصي / طباعة | Copy / Download as text file / Print |
| toast.copied | تم النسخ | Copied |
| auth.mfa.setup.saved_check | حفظت الرموز في مكان آمن | I've saved these codes somewhere safe |
| auth.mfa.setup.finish | إنهاء | Finish |
| auth.mfa.setup.leave_warn | لم تؤكد حفظ رموز الاسترداد. إذا خرجت الآن لن تتمكن من رؤيتها مرة أخرى. | You haven't confirmed you saved your recovery codes. If you leave now you won't be able to see them again. |
| auth.mfa.setup.done | تم تفعيل التحقق بخطوتين. | Two-step verification is on. |

RTL: QR + key block, recovery code grid and the key are `dir="ltr"`; the code list numbering is Western digits
and reads left→right inside its LTR box; the step text stays RTL. App names stay in Latin.
A11y: QR has the alt text above; the setup key is selectable text grouped in 4s with a copy button; code list is
an `<ol>` (not an image) in a mono font; the download is a `.txt` named `recovery-codes.txt` (no company or user
name in the file name — PDPL minimization); focus moves to each step heading when the step changes.

## 6. Forgot password — `/forgot`
```
┌ استعادة كلمة المرور ───────────────────────┐
│ أدخل بريدك وسنرسل لك رابطاً لتعيين كلمة   │
│ مرور جديدة.                                │
│ ⟨ البريد الإلكتروني ⟩                       │
│ [ إرسال الرابط ]                            │
│ رجوع لتسجيل الدخول                         │
└────────────────────────────────────────────┘
 after submit (ALWAYS, whether the email exists or not):
┌ تحقّق من بريدك ─────────────────────────────┐
│ إذا كان البريد مسجلاً لدينا، سيصلك رابط … │
│ [ رجوع لتسجيل الدخول ]   إعادة الإرسال (بعد 60 ث) │
└────────────────────────────────────────────┘
```
States: Loading = busy button · Error = only network/server (never "email not found") · Empty/Denied N/A.
Resend is rate-limited client-side (60 s countdown, a UX default) — the server limit is the real one.

| Key | Arabic | English |
|-----|--------|---------|
| auth.forgot.title | استعادة كلمة المرور | Reset your password |
| auth.forgot.subtitle | أدخل بريدك الإلكتروني وسنرسل لك رابطاً لتعيين كلمة مرور جديدة. | Enter your email and we'll send you a link to set a new password. |
| auth.forgot.submit | إرسال الرابط | Send link |
| auth.forgot.sent_title | تحقّق من بريدك | Check your email |
| auth.forgot.sent_body | إذا كان البريد {email} مسجلاً لدينا، سيصلك رابط خلال دقائق. تحقّق من مجلد الرسائل غير المرغوبة أيضاً. | If {email} is registered with us, you'll get a link within a few minutes. Check your spam folder too. |
| auth.forgot.resend_in | إعادة الإرسال بعد {seconds, plural, one {ثانية واحدة} two {ثانيتين} few {# ثوانٍ} many {# ثانية} other {# ثانية}} | Resend in {seconds, plural, one {# second} other {# seconds}} |
| auth.forgot.resend | إعادة الإرسال | Resend |

A11y: the "sent" panel replaces the form and its heading receives focus; the countdown is NOT a live region
(would chatter) — only the final "resend available" state is announced politely.

## 7. Set a new password — `/reset?token=…`
```
┌ تعيين كلمة مرور جديدة ─────────────────────┐
│ ⟨ كلمة المرور الجديدة              👁 ⟩     │
│   ✓ 12 حرفاً على الأقل                      │
│   ✓ ليست من كلمات المرور المسرّبة الشائعة   │
│ ⟨ تأكيد كلمة المرور                 👁 ⟩     │
│ ⓘ سيتم تسجيل خروجك من كل الأجهزة.          │
│ [ حفظ كلمة المرور ]                         │
└────────────────────────────────────────────┘
```
| State | Behavior |
|-------|----------|
| Loading | Token check on open: skeleton of the card; then form |
| Error — token invalid/expired/used | Replace the form: `auth.reset.link_invalid` + [طلب رابط جديد] → `/forgot` |
| Error — policy fail (server) | Inline under the field with the failed rule |
| Success | Redirect to `/login` with `auth.login.reset_done` (all sessions ended — spec §5) |
| Empty / Denied | N/A |
Policy values are an open question (README Q3); the checklist renders whatever rules the server returns.

| Key | Arabic | English |
|-----|--------|---------|
| auth.reset.title | تعيين كلمة مرور جديدة | Set a new password |
| auth.field.new_password | كلمة المرور الجديدة | New password |
| auth.field.confirm_password | تأكيد كلمة المرور | Confirm password |
| auth.policy.min_length | {n, plural, one {حرف واحد} two {حرفان} few {# أحرف} many {# حرفاً} other {# حرف}} على الأقل | At least {n, plural, one {# character} other {# characters}} |
| auth.policy.not_breached | ليست من كلمات المرور المسرّبة أو الشائعة | Not a common or leaked password |
| auth.validation.mismatch | كلمتا المرور غير متطابقتين. | The passwords don't match. |
| auth.reset.signout_note | بعد الحفظ سيتم تسجيل خروجك من كل الأجهزة. | After saving, you'll be signed out on all devices. |
| auth.reset.submit | حفظ كلمة المرور | Save password |
| auth.reset.link_invalid | هذا الرابط غير صالح أو انتهت صلاحيته أو سبق استخدامه. اطلب رابطاً جديداً. | This link is invalid, has expired, or was already used. Request a new one. |
| auth.reset.request_new | طلب رابط جديد | Request a new link |

A11y: `autocomplete="new-password"` on both fields; the checklist is a list linked to the field via
`aria-describedby`, each item states met / not met in text ("مستوفى / غير مستوفى"), not only ✓ color;
the token is removed from the URL after it is read (history.replaceState) so it doesn't sit in history.

## 8. Accept invitation — `/invite?token=…`
Spec §5: invite → email link (48 h) → set password → MFA → active.
```
┌ أهلاً بك في {company} ─────────────────────┐
│ وصلتك دعوة من {inviter} للانضمام بدور {role}. │
│ البريد: user@example.com (للعرض)            │
│ ⟨ الاسم الكامل بالعربية ⟩                   │
│ ⟨ الاسم الكامل بالإنجليزية ⟩ (اختياري)      │
│ ⟨ كلمة المرور ⟩  + checklist (as §7)        │
│ ⟨ تأكيد كلمة المرور ⟩                       │
│ لغة الواجهة: (•) العربية ( ) English        │
│ [ إنشاء الحساب ]                            │
└────────────────────────────────────────────┘
```
Next: MFA setup (§5) if the role requires it, else Home.
States: Loading = token check skeleton · Error expired → `auth.invite.expired` (no self-service resend: only the
inviter can resend — avoids letting anyone with an old link trigger mail) · Error already accepted →
`auth.invite.used` + [تسجيل الدخول] · Existing global user (already has an account in another company) →
no password fields, show `auth.invite.existing` + [تسجيل الدخول للقبول] · Denied N/A.

| Key | Arabic | English |
|-----|--------|---------|
| auth.invite.title | أهلاً بك في {company} | Welcome to {company} |
| auth.invite.subtitle | وصلتك دعوة من {inviter} للانضمام بدور «{role}». أكمل البيانات لإنشاء حسابك. | You've been invited by {inviter} to join as "{role}". Complete the details to create your account. |
| auth.field.name_ar / name_en | الاسم الكامل بالعربية / الاسم الكامل بالإنجليزية (اختياري) | Full name in Arabic / Full name in English (optional) |
| auth.field.ui_language | لغة الواجهة | Interface language |
| auth.invite.submit | إنشاء الحساب | Create account |
| auth.invite.expired | انتهت صلاحية هذه الدعوة (صالحة 48 ساعة). اطلب من {inviter} إرسال دعوة جديدة. | This invitation has expired (it's valid for 48 hours). Ask {inviter} to send a new one. |
| auth.invite.used | تم قبول هذه الدعوة من قبل. ادخل بحسابك. | This invitation was already accepted. Sign in to your account. |
| auth.invite.existing | لديك حساب لدينا بهذا البريد. ادخل به لقبول الدعوة إلى {company}. | You already have an account with this email. Sign in to accept the invitation to {company}. |
| auth.invite.accept_signin | تسجيل الدخول للقبول | Sign in to accept |

RTL: `{inviter}` and `{company}` may be Latin → wrap in `<bdi>`. Email shown read-only, `dir="ltr"`.

## 9. Session timeout warning (dialog over any signed-in page)
Spec: idle 30 min, absolute 12 h. Warning at idle 28 min (UX default, README card decision 6).
```
┌ هل ما زلت هنا؟ ─────────────────────────────┐
│ سيتم تسجيل خروجك خلال 2:00 لعدم النشاط.     │
│ [ متابعة العمل ]   [ تسجيل الخروج ]          │
└─────────────────────────────────────────────┘
```
- Absolute limit (12 h) cannot be extended: warning 10 min before → `auth.session.absolute_warn`, only [حسناً، فهمت] + save hint.
- After sign-out: `/login?reason=idle` with `auth.login.signed_out_idle` and the return URL. Unsaved form data
  is NOT stored client-side (PII) — the warning tells the user to save.
- 401 during a request (session ended elsewhere, e.g. password reset): dialog `auth.session.ended` + [تسجيل الدخول].

| Key | Arabic | English |
|-----|--------|---------|
| auth.session.idle_title | هل ما زلت هنا؟ | Are you still there? |
| auth.session.idle_body | سيتم تسجيل خروجك خلال {time} بسبب عدم النشاط. احفظ أي تعديل قبل ذلك. | You'll be signed out in {time} due to inactivity. Save any changes before then. |
| auth.session.stay | متابعة العمل | Stay signed in |
| auth.session.absolute_warn | ستنتهي جلستك خلال {minutes, plural, one {دقيقة واحدة} two {دقيقتين} few {# دقائق} many {# دقيقة} other {# دقيقة}} (الحد الأقصى 12 ساعة). احفظ عملك ثم ادخل من جديد. | Your session ends in {minutes, plural, one {# minute} other {# minutes}} (12-hour maximum). Save your work, then sign in again. |
| auth.session.ended | انتهت جلستك. ادخل مرة أخرى للمتابعة. | Your session has ended. Sign in again to continue. |
| action.ok_understood | حسناً، فهمت | OK, got it |

A11y: `role="alertdialog"`, focus on [متابعة العمل]; the countdown text updates visually every second but is
announced only at open and at 30 s left (`aria-live` off in between) — WCAG 2.2.1 satisfied by "stay".

## Audit hooks (spec §10) — what the UI must not hide
login success/fail, MFA enable/disable/reset, recovery-code use are audited server-side; the UI shows the user
their own recent sign-ins in My account (03 §5).
