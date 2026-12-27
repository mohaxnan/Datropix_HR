# 17 — Notifications by e-mail: mail texts, company e-mail settings, mail log, my e-mail choices

> Card T-0173 slice S0 · Status: DRAFT v1.1 for build (claude-ux, 2026-12-21; v1.1 2026-12-27: mail log route `/admin/email/log`, PR #813 review) · Conventions, states, terms: README.md
> Sources: the card's rules E1–E11 and the S1 / S2 / S4 / S5 contracts written in it; existing in-app labels in
> `packages/i18n/locales/*/notifications.json`. Our own design and wording (CONSTRAINTS rule 20).
> Mail templates (minijinja, the closed catalog): [email-templates/](email-templates/README.md).
> **[D#]** decision taken here (§8), **[A#]** assumption for the builder to confirm.

## 0. Who uses it, for what job
| Person | Job | Where |
|--------|-----|-------|
| Approver (manager, HR, payroll) | Learn that something waits for him without opening the system, open it in one click | §1 the mails |
| Employee | Hear that a request was decided, a letter or payslip is ready | §1 |
| HR admin (`alerts.email.manage`) | Connect the company's mail server once, prove it works, choose which kinds go by mail, see what was sent and fix failures | §2 settings, §3 log |
| Everybody | Choose the language and rhythm of mails or stop the optional ones | §4 my choices |

## 1. The mails (all text is in the templates; this section is the readable copy)
Rule E1 in words: a mail says **what kind** of thing happened, **how many**, in **which company**, and gives **one
link**. Never who, how much, why, which date or which document. Every mail also says so («لا يحتوي هذا البريد على
أي تفاصيل شخصية…») so a short mail reads as deliberate, not broken. **[D1]**

### 1.1 Kind lines (singular subject · count line). Arabic plural forms: one / two / few (3–10) / many (11–99) / other (100+, 0 unused)
| Kind | Arabic: one notice (subject) | Arabic: count line | English: one notice | English: count line |
|------|------|------|------|------|
| APPROVAL_WAITING (mandatory) | طلب موافقة جديد بانتظار قرارك | {n, plural, one {طلب موافقة واحد بانتظار قرارك} two {طلبا موافقة بانتظار قرارك} few {# طلبات موافقة بانتظار قرارك} many {# طلب موافقة بانتظار قرارك} other {# طلب موافقة بانتظار قرارك}} | An approval request is waiting for your decision | {n, plural, one {1 approval request is waiting for your decision} other {# approval requests are waiting for your decision}} |
| APPROVAL_REMINDER (mandatory) | تذكير: طلب موافقة ما زال بانتظار قرارك | {n, plural, one {تذكير: طلب موافقة واحد ما زال بانتظار قرارك} two {تذكير: طلبا موافقة ما زالا بانتظار قرارك} few {تذكير: # طلبات موافقة ما زالت بانتظار قرارك} many {تذكير: # طلب موافقة ما زالت بانتظار قرارك} other {…same as many}} | Reminder: an approval request is still waiting for your decision | {n, plural, one {Reminder: 1 approval request is still waiting…} other {Reminder: # approval requests are still waiting…}} |
| REQUEST_APPROVED | تمت الموافقة على طلب | {n, plural, one {تمت الموافقة على طلب واحد} two {تمت الموافقة على طلبين} few {تمت الموافقة على # طلبات} many {تمت الموافقة على # طلباً} other {تمت الموافقة على # طلب}} | A request was approved | {n, plural, one {1 request was approved} other {# requests were approved}} |
| REQUEST_REJECTED | لم تتم الموافقة على طلب | {n, plural, one {لم تتم الموافقة على طلب واحد} two {… على طلبين} few {… على # طلبات} many {… على # طلباً} other {… على # طلب}} | A request was not approved | {n, plural, one {1 request was not approved} other {# requests were not approved}} |
| LETTER_READY | خطاب جاهز للتنزيل | {n, plural, one {خطاب واحد جاهز للتنزيل} two {خطابان جاهزان للتنزيل} few {# خطابات جاهزة للتنزيل} many {# خطاباً جاهزاً للتنزيل} other {# خطاب جاهز للتنزيل}} | A letter is ready to download | {n, plural, one {1 letter is ready…} other {# letters are ready…}} |
| PAYSLIP_AVAILABLE | قسيمة راتب جديدة متاحة | {n, plural, one {قسيمة راتب واحدة جديدة متاحة} two {قسيمتا راتب جديدتان متاحتان} few {# قسائم رواتب جديدة متاحة} many {# قسيمة راتب جديدة متاحة} other {…same}} | A new payslip is available | {n, plural, one {1 new payslip is available} other {# new payslips are available}} |
| TASK_DUE_TODAY | مهمة مستحقة اليوم | {n, plural, one {مهمة واحدة مستحقة اليوم} two {مهمتان مستحقتان اليوم} few {# مهام مستحقة اليوم} many {# مهمة مستحقة اليوم} other {…same}} | A task is due today | {n, plural, one {1 task is due today} other {# tasks are due today}} |
| TASK_OVERDUE | مهمة متأخرة | {n, plural, one {مهمة واحدة متأخرة} two {مهمتان متأخرتان} few {# مهام متأخرة} many {# مهمة متأخرة} other {…same}} | A task is overdue | {n, plural, one {1 task is overdue} other {# tasks are overdue}} |
| DOCUMENT_EXPIRING | قرب انتهاء صلاحية مستند | {n, plural, one {قرب انتهاء صلاحية مستند واحد} two {… مستندين} few {… # مستندات} many {… # مستنداً} other {… # مستند}} | A document is about to expire | {n, plural, one {1 document is about to expire} other {# documents are about to expire}} |
| (total) | — | {n, plural, one {إشعار جديد واحد} two {إشعاران جديدان} few {# إشعارات جديدة} many {# إشعاراً جديداً} other {# إشعار جديد}} | — | {n, plural, one {1 new notification} other {# new notifications}} |

«لم تتم الموافقة» instead of «رُفض»: same fact, softer in a lock-screen preview; the decision and its reason are
inside the system. **[D2]** No month on the payslip line and no due date on tasks: they come from `params` (E1).

### 1.2 Subject, heading, body, footer
| Part | Arabic | English |
|------|--------|---------|
| Subject: one notice | {kind one notice} · {company} | {kind one notice} · {company} |
| Subject: several of one kind | {kind count line} · {company} | same |
| Subject: several kinds, an approval among them | إجراء مطلوب: {total} · {company} | Action needed: {total} · {company} |
| Subject: several kinds, no approval | {total} · {company} | {total} · {company} |
| Subject: daily / weekly digest | ملخصك اليومي: {total} · {company} / ملخصك الأسبوعي: … | Your daily summary: {total} · {company} / Your weekly summary: … |
| Subject: test | رسالة تجربة لإعدادات البريد · {company} | Test message for your e-mail settings · {company} |
| Heading: digest | ملخص إشعاراتك اليومي / الأسبوعي | Your daily / weekly notification summary |
| Heading: test | رسالة تجربة | Test message |
| Intro: one notice | لديك إشعار جديد في {company}. | You have a new notification in {company}. |
| Intro: several of one kind | لديك إشعارات جديدة في {company}. | You have new notifications in {company}. |
| Intro: several kinds (list follows) | وصلتك هذه الإشعارات الجديدة في {company}: | You have these new notifications in {company}: |
| Intro: digest (list follows) | منذ الملخص السابق وصلتك هذه الإشعارات في {company}: | Since your last summary, you received these notifications in {company}: |
| Intro: test | إذا وصلتك هذه الرسالة فإعدادات خادم البريد في {company} تعمل كما يجب. لا يلزم أي إجراء آخر. | If this message reached you, the mail server settings of {company} work. Nothing else is needed. |
| Privacy line (not on test) | لا يحتوي هذا البريد على أي تفاصيل شخصية؛ تظهر التفاصيل بعد تسجيل الدخول فقط. | This e-mail holds no personal details; you see them only after you sign in. |
| Button | فتح الإشعار (one) / فتح الإشعارات / فتح إعدادات البريد (test) | Open the notification / Open notifications / Open e-mail settings |
| Link fallback | إذا لم يعمل الزر، انسخ هذا العنوان والصقه في المتصفح: | If the button does not work, copy this address into your browser: |
| Footer: why (instant) | وصلك هذا البريد لأن الإشعارات بالبريد مفعّلة في {company}. | You receive this because {company} sends notifications by e-mail. |
| Footer: why (digest) | وصلك هذا البريد لأن الإشعارات بالبريد مفعّلة في {company} واخترت استلامها في ملخص يومي / أسبوعي. | You receive this because {company} sends notifications by e-mail and you chose a daily / weekly summary. |
| Footer: why (mode OFF, mandatory kind) | رسائل البريد متوقفة في تفضيلاتك، لكن {company} تجعل طلبات الموافقة إلزامية بالبريد حتى لا يتأخر أي قرار؛ لذلك تصلك هذه الرسائل وحدها. | E-mail is turned off in your preferences, but {company} makes approval requests mandatory by e-mail so that no decision is delayed; these are the only messages you receive. |
| Footer: why (test) | طُلبت هذه الرسالة من صفحة إعدادات البريد في {company} باستخدام حسابك. إذا لم تطلبها فأبلغ مدير الموارد البشرية في شركتك. | This message was requested from the e-mail settings page of {company} with your account. If you did not request it, tell your company's HR admin. |
| Footer: change (not on test) | لتغيير طريقة استلام البريد أو لغته أو لإيقافه: [تفضيلات البريد] | To change how and in which language you receive e-mail, or to turn it off: [E-mail preferences] |
| Footer: safety | لا يطلب منك هذا البريد أي كلمة مرور أو رمز تحقق. | This e-mail never asks for a password or a verification code. |
| Footer: replies | يمكنك الرد على هذا البريد للتواصل مع {company}. (reply-to saved) / هذه رسالة آلية؛ لا تُقرأ الردود عليها. | You can reply to this e-mail to contact {company}. / This is an automatic message; replies are not read. |
| Footer: sender | أُرسلت عبر {product} نيابةً عن {company}. | Sent by {product} on behalf of {company}. |

### 1.3 Layout, RTL and accessibility of the mail
- `multipart/alternative`: plain text always (screen readers in plain-text clients, watches, previews), HTML second.
- HTML: `lang` + `dir` on `<html>`, `<body>`, every content table and cell; `text-align` and list padding on the
  start side (right in Arabic); layout tables carry `role="presentation"`; one `<h1>`; a real `<ul>` for the
  counts; the button is a real link (≥ 44 px tall), and the same link is written out under it (LTR, breakable).
- Colours from the design tokens: text slate-900 `#0F172A` on white, secondary text slate-600 `#475569` (7.5:1),
  button teal-700 `#0F5E66` with white text (7.6:1), card border slate-200. Light scheme only (`color-scheme: light`).
- Font stack without a download: `'IBM Plex Sans Arabic', Tahoma, Arial` (ar), `'IBM Plex Sans', Arial` (en).
- The company name stands in `<bdi>` in the HTML; in the subject it comes last after « · » so a Latin name cannot
  reorder the Arabic words. No hidden tracking image, no external image, no logo (E11; a logo would need a hosted
  file). **[D3]**
- A hidden preheader repeats the heading, so the inbox preview shows the kind, not the footer.

## 2. Company e-mail settings — settings hub section «البريد الإلكتروني» (S4, `alerts.email.manage`)
```
┌ الإعدادات › البريد الإلكتروني ────────────────────────────────────────────────────────────┐
│ إرسال الإشعارات بالبريد                                           [ مفعّل ◯━ ]               │
│ تصل الإشعارات داخل النظام دائماً؛ البريد نسخة إضافية لا تحمل أي تفاصيل شخصية.              │
│                                                                                            │
│ خادم البريد                                             الحالة: ● يعمل · آخر تجربة {date}   │
│ ⟨ عنوان الخادم ⟩ smtp.example.com      ⟨ المنفذ ▾ ⟩ 587      ⟨ نوع الاتصال الآمن ▾ ⟩ STARTTLS │
│ ⟨ اسم المستخدم ⟩                        ⟨ كلمة المرور ⟩ ●●●● محفوظة   [ تغيير كلمة المرور ]   │
│ ⟨ عنوان المُرسِل ⟩ hr-notices@example.com  ⟨ اسم المُرسِل بالعربية ⟩ ⟨ … بالإنجليزية ⟩          │
│ ⟨ عنوان الردود (اختياري) ⟩                                                                  │
│ [ حفظ الإعدادات ]   [ أرسل لي رسالة تجربة ]                                                  │
│                                                                                            │
│ الإشعارات التي تُرسل بالبريد                                                                │
│ [x] طلب موافقة جديد            إلزامي للمستلم                                               │
│ [x] تذكير بطلب موافقة           إلزامي للمستلم                                               │
│ [x] الموافقة على طلب   [x] عدم الموافقة على طلب   [x] خطاب جاهز   [x] قسيمة راتب جديدة …       │
│                                                                                            │
│ موعد الملخصات   ⟨ الساعة ▾ ⟩ 7:00 ص     ⟨ يوم الملخص الأسبوعي ▾ ⟩ الأحد   (بتوقيت السعودية)  │
│ [ سجل البريد › ]                                                                            │
└────────────────────────────────────────────────────────────────────────────────────────────┘
```
- The password field never shows a value: when `password_set` it shows «محفوظة» and a button to replace it; an
  empty field on save keeps the stored one (contract: absent = keep).
- «أرسل لي رسالة تجربة» uses the **saved** settings: while the form has unsaved changes the button is replaced by
  the hint `email.settings.test.save_first` (no disabled button + tooltip, README rule). **[D4]**
- Turning the switch on while the state is `UNTESTED` is allowed, with the warning `email.settings.enable.untested`.
- Server choice `transport` (COMPANY / PLATFORM) appears only when `platform_sender_available`; otherwise the page
  shows the company server form only and no word about a platform sender.
- Host, user, from, reply-to and port are LTR inputs (`dir="ltr"`), aligned to the start of the form.

## 3. Mail log — `/admin/email/log` (S4)
```
┌ سجل البريد ──────────────────────────────────────────────────────────────────────────────┐
│ آخر 24 ساعة: 120 أُرسلت · 2 لم تُرسل · 1 ربما أُرسلت                                       │
│ 4 أشخاص لا يستلمون البريد: 3 أوقفوه · عنوان واحد موقوف   [ العناوين الموقوفة › ]          │
│ ⟨ الحالة ▾ ⟩ ⟨ النوع ▾ ⟩ ⟨ من ⟩ ⟨ إلى ⟩                                                     │
│ المستلم       النوع    المحتوى                    الحالة            الوقت        إجراء     │
│ اسم تجريبي    إشعار    3 طلبات موافقة…             ● أُرسلت          10:02 ص                │
│ اسم تجريبي    ملخص     12 إشعاراً جديداً            ● لم تُرسل        07:00 ص   [إعادة الإرسال]│
│                         سبب: رفض الخادم بيانات الدخول                                     │
│ اسم تجريبي    إشعار    مهمة واحدة متأخرة            ◐ ربما أُرسلت     09:15 ص   [إعادة الإرسال]│
└──────────────────────────────────────────────────────────────────────────────────────────┘
```
- «المحتوى» reuses the kind count lines of §1.1 (the same words the person saw).
- Status is a chip with text, never colour only (WCAG 1.4.1).
- Resend opens a confirm dialog; for `OUTCOME_UNKNOWN` the dialog says the person may get it twice.

## 4. My e-mail choices — under the person's own menu (S5)
```
┌ إشعارات البريد ─────────────────────────────────────────────────────────┐
│ تصل إشعاراتك داخل النظام كما هي؛ هذه الاختيارات للبريد فقط.              │
│ لغة الرسائل   ( ) لغة الشركة (العربية)  (•) العربية  ( ) English          │
│ طريقة الاستلام                                                          │
│ (•) فوراً — رسالة واحدة تجمع كل جديد خلال دقيقة تقريباً                  │
│ ( ) ملخص يومي — الساعة 7:00 ص                                            │
│ ( ) ملخص أسبوعي — الأحد الساعة 7:00 ص                                    │
│ ( ) إيقاف — لا بريد، إلا الإشعارات الإلزامية                             │
│ الإشعارات بالبريد                                                        │
│ 🔒 طلب موافقة جديد — إلزامي: تجعله شركتك يصل بالبريد حتى لا يتأخر قرار     │
│ [x] الموافقة على طلب   [x] خطاب جاهز   [ ] قرب انتهاء مستند …            │
│ [ حفظ ]                                                                  │
└─────────────────────────────────────────────────────────────────────────┘
```
- Mandatory kinds are shown as locked text rows (icon + reason), not disabled checkboxes.
- Kinds the company does not send by e-mail are not listed; one line says how many are in-app only.
- Company e-mail off: the page shows only the empty state `me.email.company_off` (nothing to choose).

## 5. Copy (Arabic first). Keys are proposals for the web i18n files (namespace `notifications`, prefix `email.`)
### 5.1 Kind labels (lists in §2 and §4, log filters)
| Key | Arabic | English |
|-----|--------|---------|
| email.kind.APPROVAL_WAITING | طلب موافقة جديد | New approval request |
| email.kind.APPROVAL_REMINDER | تذكير بطلب موافقة | Approval reminder |
| email.kind.REQUEST_APPROVED | الموافقة على طلب | Request approved |
| email.kind.REQUEST_REJECTED | عدم الموافقة على طلب | Request not approved |
| email.kind.LETTER_READY | خطاب جاهز | Letter ready |
| email.kind.PAYSLIP_AVAILABLE | قسيمة راتب جديدة | New payslip |
| email.kind.TASK_DUE_TODAY | مهمة مستحقة اليوم | Task due today |
| email.kind.TASK_OVERDUE | مهمة متأخرة | Overdue task |
| email.kind.DOCUMENT_EXPIRING | قرب انتهاء مستند | Document about to expire |
| email.kind.count.<KIND> | the count lines of §1.1 (log «المحتوى» column) | same |
| email.kind.mandatory | إلزامي للمستلم | Mandatory for the recipient |
| email.kind.mandatory_hint | لا يمكن للمعتمِد إيقاف رسائل طلبات الموافقة حتى لا يتأخر أي قرار. | Approvers cannot turn off approval mails, so that no decision is delayed. |

### 5.2 Company settings (§2)
| Key | Arabic | English |
|-----|--------|---------|
| email.settings.title | البريد الإلكتروني | Email |
| email.settings.desc (hub card) | إرسال الإشعارات بالبريد، خادم البريد، وسجل الرسائل. | Notifications by e-mail, mail server and message log. |
| email.settings.enabled | إرسال الإشعارات بالبريد | Send notifications by e-mail |
| email.settings.enabled_hint | تصل الإشعارات داخل النظام دائماً؛ البريد نسخة إضافية لا تحمل أي تفاصيل شخصية. | Notifications always arrive in the app; e-mail is an extra copy with no personal details. |
| email.settings.enable.untested | لم تُرسَل رسالة تجربة بعد. ننصح بإرسال رسالة تجربة قبل التفعيل. | No test message has been sent yet. We recommend sending one before you turn this on. |
| email.settings.server.title | خادم البريد | Mail server |
| email.settings.server.hint | استخدم خادم بريد شركتك (مثل Microsoft 365 أو Google Workspace) وصندوقاً مخصصاً للإشعارات. | Use your company's mail server (such as Microsoft 365 or Google Workspace) and a mailbox kept for notices. |
| email.settings.transport | الإرسال عبر | Send through |
| email.settings.transport.COMPANY / PLATFORM | خادم بريد الشركة / خادم {product} | The company's mail server / {product}'s server |
| email.settings.host | عنوان الخادم | Server address |
| email.settings.host_hint | العنوان العام لخادم الإرسال، مثل smtp.example.com | The public address of the sending server, e.g. smtp.example.com |
| email.settings.port | المنفذ | Port |
| email.settings.port.587 / 465 / 25 / 2525 | 587 (الموصى به) / 465 / 25 / 2525 | 587 (recommended) / 465 / 25 / 2525 |
| email.settings.security | نوع الاتصال الآمن | Secure connection |
| email.settings.security.STARTTLS | STARTTLS (يُستخدم عادةً مع المنفذ 587) | STARTTLS (usually with port 587) |
| email.settings.security.TLS | TLS مباشر (يُستخدم عادةً مع المنفذ 465) | Direct TLS (usually with port 465) |
| email.settings.security_hint | الاتصال مشفّر دائماً، ويُتحقق من شهادة الخادم. | The connection is always encrypted and the server certificate is checked. |
| email.settings.username | اسم المستخدم | User name |
| email.settings.password | كلمة المرور | Password |
| email.settings.password.saved | محفوظة | Saved |
| email.settings.password.change | تغيير كلمة المرور | Change password |
| email.settings.password.keep_hint | اتركها فارغة للإبقاء على كلمة المرور المحفوظة. لا تُعرض كلمة المرور بعد حفظها. | Leave empty to keep the saved password. A saved password is never shown. |
| email.settings.from_address | عنوان المُرسِل | Sender address |
| email.settings.from_address_hint | يجب أن يسمح خادمك بالإرسال من هذا العنوان، مثل hr-notices@example.com | Your server must allow sending from this address, e.g. hr-notices@example.com |
| email.settings.from_name_ar / en | اسم المُرسِل بالعربية / اسم المُرسِل بالإنجليزية | Sender name in Arabic / Sender name in English |
| email.settings.reply_to | عنوان الردود (اختياري) | Reply-to address (optional) |
| email.settings.reply_to_hint | إذا تركته فارغاً، تقول الرسائل إن الردود عليها لا تُقرأ. | If empty, mails say that replies are not read. |
| email.settings.state | الحالة | Status |
| email.settings.state.UNTESTED | لم يُجرَّب بعد | Not tested yet |
| email.settings.state.OK | يعمل | Working |
| email.settings.state.AUTH_FAILED | رفض الخادم بيانات الدخول — الإرسال متوقف | The server refused the sign-in — sending is paused |
| email.settings.state.UNREACHABLE | تعذّر الوصول إلى الخادم | Server unreachable |
| email.settings.state.AUTH_FAILED_help | صحّح اسم المستخدم أو كلمة المرور ثم احفظ؛ يُستأنف الإرسال بعد الحفظ. | Correct the user name or password and save; sending resumes after you save. |
| email.settings.state.verified_at | آخر تجربة ناجحة: {date} | Last successful test: {date} |
| email.settings.kinds.title | الإشعارات التي تُرسل بالبريد | Notifications sent by e-mail |
| email.settings.kinds.hint | الإشعارات الأخرى تبقى داخل النظام فقط. | Other notifications stay in the app only. |
| email.settings.digest.title | موعد الملخصات | Summary time |
| email.settings.digest.hour | ساعة الملخص (بتوقيت السعودية) | Summary hour (Saudi time) |
| email.settings.digest.weekly_day | يوم الملخص الأسبوعي | Weekly summary day |
| email.settings.digest.hint | لمن اختار ملخصاً يومياً أو أسبوعياً بدل الرسائل الفورية. | For people who chose a daily or weekly summary instead of instant mails. |
| email.settings.save | حفظ الإعدادات | Save settings |
| email.settings.saved | تم حفظ إعدادات البريد. | E-mail settings saved. |
| email.settings.saved_untested | تم الحفظ. تغيّر الخادم، فأرسل رسالة تجربة للتأكد. | Saved. The server changed, so send a test message to make sure. |
| email.settings.test | أرسل لي رسالة تجربة | Send me a test message |
| email.settings.test.save_first | احفظ التغييرات أولاً؛ رسالة التجربة تستخدم الإعدادات المحفوظة. | Save your changes first; the test uses the saved settings. |
| email.settings.test.queued | جارٍ إرسال رسالة التجربة إلى بريد تسجيل الدخول الخاص بك. تظهر النتيجة هنا وفي سجل البريد خلال دقيقة. | Sending a test message to your sign-in e-mail. The result shows here and in the mail log within a minute. |
| email.settings.test.ok | وصلت رسالة التجربة إلى خادم البريد. تحقق من صندوق الوارد (وصندوق الرسائل غير المرغوبة). | The test message was accepted by the mail server. Check your inbox (and junk folder). |
| email.settings.test.failed | لم تُرسل رسالة التجربة: {reason} | The test message was not sent: {reason} |
| email.settings.readonly | لديك صلاحية العرض فقط؛ يغيّر هذه الإعدادات من لديه صلاحية «إدارة البريد». | View only; people with the "Manage e-mail" permission change these settings. |
| email.settings.log_link | سجل البريد | Mail log |
| email.settings.empty | لم يُضبط خادم بريد بعد. أدخل بيانات خادم بريد شركتك لتبدأ. | No mail server set up yet. Enter your company's mail server to start. |

### 5.3 Mail log (§3)
| Key | Arabic | English |
|-----|--------|---------|
| email.log.title | سجل البريد | Mail log |
| email.log.summary.24h | آخر 24 ساعة: {sent} أُرسلت · {failed} لم تُرسل · {unknown} ربما أُرسلت | Last 24 hours: {sent} sent · {failed} not sent · {unknown} may have been sent |
| email.log.summary.no_mail | {n, plural, zero {يستلم الجميع البريد.} one {شخص واحد لا يستلم البريد:} two {شخصان لا يستلمان البريد:} few {# أشخاص لا يستلمون البريد:} many {# شخصاً لا يستلمون البريد:} other {# شخص لا يستلمون البريد:}} | {n, plural, =0 {Everyone receives e-mail.} one {1 person receives no e-mail:} other {# people receive no e-mail:}} |
| email.log.summary.off | {n, plural, one {واحد أوقفه} two {اثنان أوقفاه} few {# أوقفوه} many {# أوقفوه} other {# أوقفوه}} | {n} turned it off |
| email.log.summary.suppressed | {n, plural, one {عنوان واحد موقوف} two {عنوانان موقوفان} few {# عناوين موقوفة} many {# عنواناً موقوفاً} other {# عنوان موقوف}} | {n, plural, one {1 address blocked} other {# addresses blocked}} |
| email.log.col.recipient / purpose / content / status / time / action | المستلم / النوع / المحتوى / الحالة / الوقت / إجراء | Recipient / Type / Content / Status / Time / Action |
| email.log.purpose.NOTICE / DIGEST / TEST | إشعار / ملخص / تجربة | Notice / Summary / Test |
| email.log.status.QUEUED | في الانتظار | Waiting |
| email.log.status.SENDING | جارٍ الإرسال | Sending |
| email.log.status.SENT | أُرسلت | Sent |
| email.log.status.FAILED | لم تُرسل | Not sent |
| email.log.status.OUTCOME_UNKNOWN | ربما أُرسلت | May have been sent |
| email.log.status.SKIPPED | لم تُرسل: المستلم ليس على رأس العمل في الشركة | Not sent: the recipient is no longer active in the company |
| email.log.status.SUPPRESSED | لم تُرسل: العنوان موقوف | Not sent: address blocked |
| email.log.unknown_help | انقطع الاتصال بعد إرسال الرسالة وقبل رد الخادم، فربما وصلت. لا يعيد النظام إرسالها تلقائياً حتى لا تصل مرتين. | The connection dropped after the message was sent and before the server answered, so it may have arrived. The system does not resend it by itself, so it never arrives twice. |
| email.log.attempts | {n, plural, one {محاولة واحدة} two {محاولتان} few {# محاولات} many {# محاولة} other {# محاولة}} | {n, plural, one {# attempt} other {# attempts}} |
| email.log.resent_from | إعادة إرسال لرسالة سابقة | Resend of an earlier message |
| email.log.resend | إعادة الإرسال | Send again |
| email.log.resend.confirm_title | إعادة إرسال الرسالة؟ | Send this message again? |
| email.log.resend.confirm_body | تُرسل رسالة جديدة بالمحتوى نفسه إلى المستلم. | A new message with the same content goes to the recipient. |
| email.log.resend.confirm_body_unknown | ربما وصلت الرسالة الأولى، فقد يستلمها الشخص مرتين. | The first message may have arrived, so the person may get it twice. |
| email.log.resend.confirm | إعادة الإرسال | Send again |
| email.log.resend.done | أُضيفت الرسالة إلى قائمة الإرسال. | The message was queued. |
| email.log.filter.status / purpose / from / to | الحالة / النوع / من تاريخ / إلى تاريخ | Status / Type / From / To |
| email.log.empty | لا توجد رسائل بعد. تظهر هنا كل رسالة بريد يرسلها النظام. | No messages yet. Every e-mail the system sends shows here. |
| email.log.empty_filtered | لا توجد رسائل تطابق هذا البحث. | No messages match this filter. |
| email.suppress.title | العناوين الموقوفة | Blocked addresses |
| email.suppress.desc | لا تُرسل رسائل إلى هذه العناوين، وتصل إشعارات أصحابها داخل النظام فقط. | No mail goes to these addresses; their owners get notifications in the app only. |
| email.suppress.reason.PERMANENT_REFUSAL | رفض خادم المستلم هذا العنوان | The recipient's server refused this address |
| email.suppress.reason.HR_MARKED | أُوقف يدوياً | Blocked by hand |
| email.suppress.clear | إلغاء الإيقاف | Unblock |
| email.suppress.clear_confirm | تُستأنف الرسائل إلى هذا الشخص. تأكد أن عنوانه صحيح الآن. | Mails to this person resume. Make sure the address is right now. |
| email.suppress.mark | إيقاف البريد لهذا الشخص | Stop e-mail to this person |
| email.suppress.mark_confirm | لن تُرسل رسائل بريد إلى هذا الشخص حتى تلغي الإيقاف أو يتغيّر بريد تسجيل دخوله. تبقى الإشعارات داخل النظام. | No e-mail goes to this person until you unblock it or the sign-in e-mail changes. In-app notifications stay. |
| email.suppress.lifted_by_change | يُلغى الإيقاف تلقائياً إذا تغيّر بريد تسجيل الدخول. | Unblocked automatically when the sign-in e-mail changes. |
| email.suppress.empty | لا توجد عناوين موقوفة. | No blocked addresses. |

### 5.4 Delivery result reasons (`last_result` codes in the log and in `email.settings.test.failed`). **[A1]** code names proposed; claude-backend keeps them or tells claude-web the real ones
| Code | Arabic | English |
|------|--------|---------|
| CONNECT_FAILED | تعذّر الاتصال بخادم البريد. تأكد من العنوان والمنفذ وأن الخادم يقبل الاتصال من الإنترنت. | Could not connect to the mail server. Check the address and port, and that the server accepts connections from the internet. |
| TLS_FAILED | تعذّر إنشاء اتصال آمن، أو شهادة الخادم غير صالحة. جرّب نوع الاتصال الآمن الآخر أو راجع مزوّد البريد. | A secure connection could not be made, or the server certificate is not valid. Try the other secure connection type or ask your mail provider. |
| AUTH_FAILED | رفض الخادم اسم المستخدم أو كلمة المرور. توقف الإرسال حتى تحفظ الإعدادات من جديد. | The server refused the user name or password. Sending is paused until you save the settings again. |
| SENDER_REFUSED | رفض الخادم الإرسال من عنوان المُرسِل. استخدم عنواناً يسمح به حسابك. | The server refused the sender address. Use an address your account may send from. |
| RECIPIENT_REFUSED | رفض خادم المستلم العنوان نهائياً، فأُوقف البريد لهذا الشخص. | The recipient's server permanently refused the address, so e-mail to this person is blocked. |
| TEMPORARY_REFUSAL | رفض الخادم الرسالة مؤقتاً. ستُعاد المحاولة تلقائياً. | The server refused the message for now. It will be tried again automatically. |
| TEMPORARY_REFUSAL_LAST | رفض الخادم الرسالة مؤقتاً في كل المحاولات. | The server refused the message for now in every attempt. |
| FORBIDDEN_ADDRESS | رُفض الاتصال: عنوان الخادم يشير الآن إلى شبكة داخلية أو خاصة. راجع العنوان مع مزوّد البريد. | Connection refused: the server address now points to an internal or private network. Check the address with your mail provider. |
| PLAINTEXT_NOT_ALLOWED | الخادم لا يدعم الاتصال الآمن، والإرسال دون تشفير غير مسموح. | The server does not support a secure connection, and sending without encryption is not allowed. |
| CONNECTION_LOST | انقطع الاتصال بعد الإرسال وقبل رد الخادم؛ ربما وصلت الرسالة. | The connection dropped after sending and before the server answered; the message may have arrived. |
| NOT_ACTIVE | المستلم ليس على رأس العمل في الشركة. | The recipient is no longer active in the company. |
| NO_ADDRESS | لا يوجد بريد تسجيل دخول صالح لهذا الشخص. | This person has no usable sign-in e-mail. |
| SUPPRESSED | عنوان المستلم موقوف. | The recipient's address is blocked. |
| SENDING_PAUSED | الإرسال متوقف لأن الخادم رفض بيانات الدخول. | Sending is paused because the server refused the sign-in. |
| (unknown code) | تعذّر الإرسال لسبب غير معروف. | Sending failed for an unknown reason. |

### 5.5 Errors and refusals on save, test and resend (field errors inline under the field, README §3)
| Server answer | Key | Arabic | English |
|---------------|-----|--------|---------|
| 422 `smtp.host` FORBIDDEN_ADDRESS (E9) | email.error.host_forbidden | لا يُسمح بهذا العنوان لأنه يشير إلى شبكة داخلية أو خاصة. أدخل العنوان العام لخادم بريد شركتك، مثل smtp.example.com. | This address is not allowed because it points to an internal or private network. Enter the public address of your company's mail server, e.g. smtp.example.com. |
| 422 `smtp.host` REQUIRED / too long | email.error.host_required / host_length | أدخل عنوان الخادم. / عنوان الخادم أطول من 253 حرفاً. | Enter the server address. / The server address is longer than 253 characters. |
| 422 `smtp.port` NOT_ALLOWED | email.error.port | اختر أحد المنافذ المسموح بها: 587 أو 465 أو 25 أو 2525. | Choose an allowed port: 587, 465, 25 or 2525. |
| 422 `smtp.security` invalid | email.error.security | اختر نوع الاتصال الآمن: STARTTLS أو TLS مباشر. | Choose a secure connection type: STARTTLS or direct TLS. |
| 422 `smtp.from_address` INVALID | email.error.from_address | عنوان المُرسِل غير صحيح الصيغة. مثال: hr-notices@example.com | The sender address is not valid. Example: hr-notices@example.com |
| 422 `smtp.reply_to` INVALID | email.error.reply_to | عنوان الردود غير صحيح الصيغة. | The reply-to address is not valid. |
| 422 `smtp.username` / `from_name_*` too long | email.error.too_long | النص أطول من {max} حرفاً. | The text is longer than {max} characters. |
| 422 `kinds` UNKNOWN_KIND | email.error.unknown_kind | أحد أنواع الإشعارات لم يعد متاحاً. حدّث الصفحة ثم احفظ مرة أخرى. | One of the notification kinds is no longer available. Reload the page and save again. |
| 422 `transport` NOT_AVAILABLE | email.error.platform_unavailable | الإرسال عبر خادم {product} غير متاح حالياً. استخدم خادم بريد شركتك. | Sending through {product}'s server is not available now. Use your company's mail server. |
| 422 `digest_hour` / `weekly_day` out of range | email.error.digest | اختر ساعة من القائمة. / اختر يوماً من القائمة. | Choose an hour from the list. / Choose a day from the list. |
| enable with no server saved (if the server refuses it) | email.error.no_server | أدخل بيانات خادم البريد واحفظها قبل تفعيل الإرسال. | Enter and save the mail server before you turn sending on. |
| 429 on test | email.error.test_rate | أُرسلت 5 رسائل تجربة خلال الساعة الأخيرة، وهو الحد. حاول بعد قليل. | 5 test messages were sent in the last hour, which is the limit. Try again later. |
| 409 `status` NOT_RESENDABLE | email.error.not_resendable | لا يمكن إعادة إرسال هذه الرسالة لأن حالتها تغيّرت. حدّث السجل. | This message can't be sent again because its status changed. Refresh the log. |
| 404 on a log row / suppression | email.error.not_found | لم تعد هذه الرسالة موجودة. حدّث السجل. | This message no longer exists. Refresh the log. |
| 422 `muted_kinds` MANDATORY_KIND (S5) | email.error.mandatory_kind | لا يمكن إيقاف «{kind}»: تجعله شركتك إلزامياً حتى لا يتأخر أي قرار. | "{kind}" can't be turned off: your company makes it mandatory so that no decision is delayed. |
| 422 `muted_kinds` too many | email.error.muted_count | لا يمكن إيقاف أكثر من 20 نوعاً. | You can't turn off more than 20 kinds. |
| 403 | (README `state.denied.*`) | | |
| other / network | (README `error.save`, `state.error.*`) | | |

### 5.6 My e-mail choices (§4)
| Key | Arabic | English |
|-----|--------|---------|
| me.email.title | إشعارات البريد | E-mail notifications |
| me.email.intro | تصل إشعاراتك داخل النظام كما هي؛ هذه الاختيارات للبريد فقط. | Your in-app notifications stay as they are; these choices are for e-mail only. |
| me.email.language | لغة الرسائل | Language of mails |
| me.email.language.default | لغة الشركة ({language}) | Company language ({language}) |
| me.email.language.AR / EN | العربية / English | العربية / English |
| me.email.mode | طريقة الاستلام | How you receive them |
| me.email.mode.INSTANT | فوراً — رسالة واحدة تجمع كل جديد خلال دقيقة تقريباً | Instantly — one mail with everything new, within about a minute |
| me.email.mode.DAILY | ملخص يومي — الساعة {time} | Daily summary — at {time} |
| me.email.mode.WEEKLY | ملخص أسبوعي — {day} الساعة {time} | Weekly summary — {day} at {time} |
| me.email.mode.OFF | إيقاف — لا بريد، إلا الإشعارات الإلزامية | Off — no e-mail except mandatory notifications |
| me.email.kinds | الإشعارات بالبريد | Notifications by e-mail |
| me.email.kind.on | استلام بالبريد | Receive by e-mail |
| me.email.kind.locked | إلزامي: تجعله شركتك يصل بالبريد حتى لا يتأخر أي قرار. | Mandatory: your company sends it by e-mail so that no decision is delayed. |
| me.email.kinds.in_app_only | {n, plural, one {نوع واحد آخر يصل داخل النظام فقط.} two {نوعان آخران يصلان داخل النظام فقط.} few {# أنواع أخرى تصل داخل النظام فقط.} many {# نوعاً آخر تصل داخل النظام فقط.} other {# نوع آخر تصل داخل النظام فقط.}} | {n, plural, one {1 other kind comes in the app only.} other {# other kinds come in the app only.}} |
| me.email.save / saved | حفظ / تم حفظ اختيارات البريد. | Save / E-mail choices saved. |
| me.email.company_off | لا ترسل شركتك الإشعارات بالبريد حالياً، فتصلك داخل النظام فقط. | Your company does not send notifications by e-mail now, so you get them in the app only. |
| me.email.suppressed | لا تصلك رسائل بريد لأن عنوانك موقوف. تواصل مع الموارد البشرية. | You get no e-mail because your address is blocked. Contact HR. |
| me.email.link (menu) | إشعارات البريد | E-mail notifications |

### 5.7 In-app notice `EMAIL_DELIVERY_FAILING` (bell, to holders of `alerts.email.manage`, at most one a day)
| Key | Arabic | English |
|-----|--------|---------|
| kind.EMAIL_DELIVERY_FAILING | تعذّر إرسال بعض رسائل البريد. الإشعارات داخل النظام تصل كالمعتاد. افتح سجل البريد لمعرفة السبب. | Some e-mails could not be sent. In-app notifications arrive as usual. Open the mail log to see why. |
| kind.EMAIL_DELIVERY_FAILING_AUTH | توقف إرسال البريد: رفض الخادم بيانات الدخول. حدّث كلمة المرور في إعدادات البريد. | E-mail sending is paused: the server refused the sign-in. Update the password in the e-mail settings. |
| settings.kinds.EMAIL_DELIVERY_FAILING | تعذّر إرسال البريد | E-mail delivery failing |
The `_AUTH` variant needs a closed param (`state: AUTH_FAILED`) on the notice. **[A2]** If S2 does not add it, only
the first line is used. For holders of `alerts.email.manage` the notice opens `/admin/email/log?status=FAILED` (the log starts
filtered on that status); for anyone else it carries no link. Built in #813 (v1.1 aligns the path with the route).
`settings.kinds.EMAIL_DELIVERY_FAILING` is not used yet: the kind is in-app only and is in no switchable kinds list.

### 5.8 Settings hub search synonyms (08 §6.2)
البريد، الإيميل، ايميل، SMTP، خادم البريد، رسالة تجربة، الملخص اليومي · email, mail, SMTP, mail server, test mail, digest.

## 6. States (QUALITY E)
| Screen | Loading | Empty | Error | Denied |
|--------|---------|-------|-------|--------|
| §2 settings | skeleton of the form | `email.settings.empty` + the form | README `state.error.*` | README `state.denied.*`; read-only holders see `email.settings.readonly` |
| §3 log | skeleton rows | `email.log.empty` / `empty_filtered` | README | README |
| §4 my choices | skeleton | `me.email.company_off` | README | — (own data) |

## 7. RTL and accessibility of the screens
- Host, port, user, addresses, `request_id`: `dir="ltr"` inputs / `<bdi dir="ltr">` in text (README rule 8).
- Status chips carry text; state badge has text + icon; colour never alone.
- The password field: `autocomplete="new-password"`, label stays «كلمة المرور» (label in name 2.5.3); the «محفوظة»
  state is text, not a placeholder.
- Test result is announced in a `role="status"` region (success) or `role="alert"` (failure).
- Locked mandatory rows in §4 are text with a lock icon (`aria-hidden`) and the reason, reachable by reading order.
- Phone width: §2 fields stack in one column; §3 rows become cards (recipient, status chip, time, action).

## 8. Decisions taken here (claude-orch may overrule)
| # | Decision | Why |
|---|----------|-----|
| D1 | Every mail says it holds no personal details and that details are after sign-in | A vague mail without the sentence looks like a bug or phishing |
| D2 | REQUEST_REJECTED reads «لم تتم الموافقة على طلب» / "not approved" | Same fact, kinder in a lock-screen preview |
| D3 | No company logo in mails in v1 | A logo means a hosted image (E11 forbids external images); an inline (CID) logo can come later as a card |
| D4 | Test uses saved settings only; unsaved form → hint instead of the button | One source of truth; the worker reads saved settings |
| D5 | Subject puts the company name last after « · » | Bidi-safe with Latin names; the kind is what the reader scans first |
| D6 | Several kinds with an approval among them → «إجراء مطلوب:» prefix | The mandatory kinds are the reason the mail exists; the prefix does not claim every item needs a decision |

## 9. Acceptance checks for S0
- [x] Every E3 kind has a singular subject and Arabic / English count forms (§1.1, templates).
- [x] Grouped mail, daily and weekly digest, test mail, footer per mode (§1.2, templates).
- [x] Settings page, log page, my choices page, `EMAIL_DELIVERY_FAILING`, every refusal incl. E9 (§5).
- [x] No name, amount, reason, person's date or document in any line (E1): the templates receive only the closed
      context in email-templates/README.md.
- [x] Templates render with minijinja 3.1.0: 894 renders, 0 errors (README "Checked by claude-ux").
