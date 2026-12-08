# 02 — Company administration: profile + legal entities, users, roles, settings, audit log

> Card T-0039 · Source: specs/platform-core.md §2, §4, §7, §9, §10 · domain-model.md §1, §7 · Conventions: README.md
> All live under the nav group "إدارة الشركة / Company admin". Who sees what (spec §2):
> OWNER = everything · HR_ADMIN = company profile + legal entities (view/edit), users (view), settings (view), audit (view) ·
> no role/integration management for HR_ADMIN. Exact permission codes come from the backend matrix; this file names
> the **intended** permission per action so the Denied state is designed (claude-backend owns the codes).

---

## 1. Company profile + legal entities — `/admin/company`
Tabs: «بيانات الشركة» · «الكيانات النظامية».
```
┌ إدارة الشركة › بيانات الشركة ─────────────────────────────────────────────┐
│ بيانات الشركة                                          [ تعديل ]          │
│ ┌ تبويب: بيانات الشركة | الكيانات النظامية ─────────────────────────────┐ │
│ │ اسم الشركة بالعربية     شركة تجريبية للتجارة                          │ │
│ │ اسم الشركة بالإنجليزية  Demo Trading Co.                               │ │
│ │ الشعار                 [صورة]  [تغيير]                                 │ │
│ │ المنطقة الزمنية · العملة · بداية الأسبوع · أيام العطلة → «الإعدادات» › │ │
│ └───────────────────────────────────────────────────────────────────────┘ │
└───────────────────────────────────────────────────────────────────────────┘
 Tab «الكيانات النظامية»:
┌───────────────────────────────────────────────────────────── [ إضافة كيان ] ┐
│ الاسم              السجل التجاري   الرقم الموحد   رقم منشأة التأمينات   الموظفون  ⋮ │
│ شركة تجريبية (الرئيسي)  1010xxxxxx   700xxxxxxx    xxxxxxxx                 —    ⋮ │
│ …                                                                            │
└──────────────────────────────────────────────────────────────────────────────┘
 Drawer «إضافة كيان / تعديل كيان» (slides in from the inline-END edge = LEFT in RTL):
  ⟨ الاسم بالعربية* ⟩ ⟨ الاسم بالإنجليزية ⟩ ⟨ رقم السجل التجاري* ⟩ ⟨ الرقم الموحد (700…)* ⟩
  ⟨ رقم ملف وزارة الموارد البشرية ⟩ ⟨ رقم منشأة التأمينات الاجتماعية ⟩
  [ حفظ ]  [ إلغاء ]
```
- Field list = domain-model §1 LegalEntity + §7 #1–7. Fields added by Phase 2 migrations (address, payroll IBAN…)
  appear in the same drawer under a "بيانات إضافية" section when the backend exposes them — claude-web renders from
  the contract, not from this list.
- Company-level operational fields (timezone, currency, week, weekend) are edited ONLY in Settings (one place per value).
- A legal entity with employees cannot be deleted → the row-menu item "حذف" stays **enabled**; selecting it opens
  an information dialog (`company.entity.delete_blocked_title` + `company.entity.delete_blocked` + [حسناً، فهمت]),
  focus on the button, focus returns to the "⋮" opener on close. No disabled-item-with-tooltip anywhere in the app:
  Radix menus skip disabled items for keyboard focus, so a keyboard or screen-reader user would never reach the
  reason (README §6). When the entity has no employees, "حذف" opens the normal destructive confirm
  (`company.entity.delete_confirm`).
  The employee count column shows "—" until the People module exists (Phase 4).
- Every save → audit (spec §10 "legal entity changes"); toast + "آخر تعديل: {who} · {when}" line under the title.

| State | Behavior |
|-------|----------|
| Loading | Skeleton: 4 label/value rows; table: 3 skeleton rows |
| Empty (entities) | `company.entities.empty` + [إضافة كيان] (OWNER/HR_ADMIN). Always ≥1 in practice (created at onboarding), but designed anyway |
| Error | README pattern, per tab (one tab failing doesn't blank the other) |
| Denied | Users without `platform.company.read` → README Denied. Read-only users see no [تعديل]/[إضافة] |
| Validation | CR = 10 digits; unified number = 10 digits starting with 7 (domain-model "700" number); checked inline; uniqueness error from server shown under the field |

| Key | Arabic | English |
|-----|--------|---------|
| company.title | بيانات الشركة | Company profile |
| company.tab.profile / entities | بيانات الشركة / الكيانات النظامية | Company details / Legal entities |
| company.field.name_ar / name_en | اسم الشركة بالعربية / اسم الشركة بالإنجليزية | Company name (Arabic) / Company name (English) |
| company.field.logo | الشعار | Logo |
| company.logo.help | PNG أو SVG، بخلفية شفافة، حتى 1 ميجابايت. | PNG or SVG with a transparent background, up to 1 MB. |
| company.ops_moved | المنطقة الزمنية والعملة وأيام العمل تُضبط من الإعدادات. | Time zone, currency and working days are set in Settings. |
| company.entities.add | إضافة كيان | Add legal entity |
| company.entity.edit | تعديل الكيان | Edit legal entity |
| company.entity.field.cr | رقم السجل التجاري | Commercial registration (CR) number |
| company.entity.field.unified | الرقم الموحد للمنشأة (700) | Unified establishment number (700) |
| company.entity.field.mhrsd | رقم ملف وزارة الموارد البشرية | MHRSD establishment file number |
| company.entity.field.gosi | رقم منشأة التأمينات الاجتماعية | GOSI establishment number |
| company.entity.col.employees | الموظفون | Employees |
| company.entity.primary | الرئيسي | Primary |
| company.entities.empty | لا توجد كيانات نظامية بعد. أضف الكيان الأول (السجل التجاري) لتربط به الموظفين لاحقاً. | No legal entities yet. Add the first one (commercial registration) so employees can be linked to it later. |
| company.entity.delete | حذف | Delete |
| company.entity.delete_blocked_title | لا يمكن حذف هذا الكيان | This legal entity can't be deleted |
| company.entity.delete_blocked | لا يمكن حذف كيان مرتبط به موظفون. انقل الموظفين أولاً. | A legal entity with employees can't be deleted. Move the employees first. |
| company.entity.delete_confirm | حذف الكيان «{entity}»؟ لا يمكن التراجع عن هذا الإجراء. | Delete the legal entity "{entity}"? This can't be undone. |
| company.validation.cr | رقم السجل التجاري 10 أرقام. | The CR number has 10 digits. |
| company.validation.unified | الرقم الموحد 10 أرقام ويبدأ بالرقم 7. | The unified number has 10 digits and starts with 7. |
| common.last_changed | آخر تعديل: {who} · {when} | Last changed by {who} · {when} |

RTL: drawer slides in from the inline-end edge (left in RTL, right in LTR) so the side nav stays visible.
Numbers (CR, 700, GOSI) are `dir="ltr"` with `font-variant-numeric: tabular-nums`. Identifier columns (CR, 700, GOSI) align to **inline-start** like
text (they are codes, not quantities); quantity/money columns (employee count) align to inline-end with tabular digits.
A11y: table has `<caption>` (visually hidden) "الكيانات النظامية"; row menu "⋮" button named "إجراءات {entity name}".

## 2. Users — `/admin/users`
```
┌ إدارة الشركة › المستخدمون ──────────────────────────────── [ دعوة مستخدم ] ┐
│ ⟨ 🔍 بحث بالاسم أو البريد ⟩   الدور ▾   الحالة ▾                           │
│ الاسم              البريد                 الدور             الحالة    آخر دخول   ⋮ │
│ نورة (اسم تجريبي)  noura@example.com      مالك الحساب       نشط       اليوم 9:12 ص ⋮ │
│ —                  invitee@example.com    أخصائي موارد بشرية بانتظار القبول (ينتهي خلال 31 ساعة) ⋮ │
│ …                                                                    صفحة 1 من 3 │
└──────────────────────────────────────────────────────────────────────────────┘
 Row menu: عرض · تعديل الأدوار · إعادة إرسال الدعوة (pending) · إلغاء الدعوة (pending) · إيقاف / إعادة تفعيل
```
Statuses: نشط · بانتظار القبول · انتهت الدعوة · موقوف. Pending rows show time left on the 48 h invitation.
A موقوف user's drawer shows `users.status.deactivated_hint` as text under the status (not a tooltip).

**Invite dialog**
```
┌ دعوة مستخدم ───────────────────────────────┐
│ ⟨ البريد الإلكتروني* ⟩                      │
│ ⟨ الدور* ▾ ⟩   ⟨ نطاق البيانات* ▾ ⟩         │
│ ⓘ هذا الدور يتطلب التحقق بخطوتين.  (OWNER/HR_ADMIN) │
│ ⓘ صلاحية الرابط 48 ساعة.                    │
│ [ إرسال الدعوة ] [ إلغاء ]                  │
└────────────────────────────────────────────┘
```
**User drawer** (عرض / تعديل الأدوار): name, email, status, MFA on/off (badge), last sign-in, role assignments
(role + data scope, add/remove), [إيقاف المستخدم]. Changing roles → confirm dialog naming the change
(security alert to OWNER, spec §9) and audited.
- **Read-only identity fields — by design, do not add actions later:** email, MFA status and password belong to
  the user's global identity, which may also be a member of other companies. The drawer shows MFA status
  **read-only**; there is NO "reset MFA", "reset password", "turn off MFA" or "change email" action for a company
  admin (T-0040 TM-29 / G3 / AC-U1). A user who lost their phone follows 03 §3 (recovery code) or platform support.
  Hint under the MFA badge: `users.mfa.readonly_note`.

**Deactivate confirm** (destructive): `users.deactivate.title` + body + [إيقاف المستخدم] (danger) / [إلغاء].
"Deactivate" ends the user's **membership in this company only** (T-0040 AC-U1): their sessions in this company
end; their account, password and MFA, and their access to any other company, are untouched. The copy says
"access to {company}" — never "can't sign in" (that would promise a global lock-out we must not perform).
Guard rails: you can't deactivate yourself; the last active OWNER can't be deactivated or lose the OWNER role
(server rule — UI shows the reason; claude-backend to confirm, README is the place to record the answer).

| State | Behavior |
|-------|----------|
| Loading | Table skeleton, 8 rows, filters disabled |
| Empty — no users but me | `users.empty` + [دعوة مستخدم] |
| Empty — filter has no match | `users.empty_filter` + [مسح الفلاتر] |
| Error | Pattern (table area) |
| Denied | Page: no `platform.user.read` → Denied. HR_ADMIN: read-only (no invite/role/deactivate buttons) |
| Invite errors | Email already a member → inline `users.invite.exists`; pending invite exists → offer [إعادة إرسال الدعوة] |

| Key | Arabic | English |
|-----|--------|---------|
| users.title | المستخدمون | Users |
| users.invite | دعوة مستخدم | Invite user |
| users.search | بحث بالاسم أو البريد | Search by name or email |
| users.filter.role / status | الدور / الحالة | Role / Status |
| users.col.name / email / role / status / last_signin | الاسم / البريد / الدور / الحالة / آخر دخول | Name / Email / Role / Status / Last sign-in |
| users.status.active / invited / expired / deactivated | نشط / بانتظار القبول / انتهت الدعوة / موقوف | Active / Invited / Invitation expired / Deactivated |
| users.invite.expires_in | ينتهي خلال {hours, plural, one {ساعة} two {ساعتين} few {# ساعات} many {# ساعة} other {# ساعة}} | Expires in {hours, plural, one {# hour} other {# hours}} |
| users.field.scope | نطاق البيانات | Data scope |
| users.scope.help | يحدد بيانات من يمكن للمستخدم الاطلاع عليها بهذا الدور. | Sets whose data this user can see with this role. |
| users.invite.mfa_note | هذا الدور يتطلب التحقق بخطوتين، وسيُطلب من المستخدم تفعيله عند أول دخول. | This role requires two-step verification; the user will set it up at first sign-in. |
| users.invite.link_note | صلاحية رابط الدعوة 48 ساعة. | The invitation link is valid for 48 hours. |
| users.invite.submit | إرسال الدعوة | Send invitation |
| users.invite.sent | تم إرسال الدعوة إلى {email}. | Invitation sent to {email}. |
| users.invite.exists | هذا البريد لديه حساب في الشركة. | This email already has an account in this company. |
| users.invite.resend / revoke | إعادة إرسال الدعوة / إلغاء الدعوة | Resend invitation / Cancel invitation |
| users.mfa.on / off | التحقق بخطوتين: مفعّل / غير مفعّل | Two-step verification: on / off |
| users.roles.edit | تعديل الأدوار | Edit roles |
| users.roles.add | إضافة دور | Add role |
| users.roles.confirm | سيتغير دور {name} من «{from}» إلى «{to}». سيصل تنبيه أمني لمالك الحساب، ويُسجَّل التغيير في سجل التدقيق. | {name}'s role will change from "{from}" to "{to}". The account owner will get a security alert, and the change is recorded in the audit log. |
| users.deactivate | إيقاف المستخدم | Deactivate user |
| users.deactivate.title | إيقاف {name}؟ | Deactivate {name}? |
| users.deactivate.body | سيتم إنهاء وصول المستخدم إلى {company} فوراً. تبقى البيانات وسجل العمل كما هي، ويمكن إعادة التفعيل لاحقاً. | This user's access to {company} ends immediately. Their data and history stay as they are, and you can reactivate them later. |
| users.status.deactivated_hint | لا يمكن الوصول إلى {company} بهذا الحساب. الوصول إلى الشركات الأخرى لا يتأثر. | This user can't access {company}. Their access to other companies isn't affected. |
| users.mfa.readonly_note | يدير المستخدم التحقق بخطوتين وكلمة المرور من «حسابي». | The user manages two-step verification and their password in My account. |
| users.result_count | {count, plural, zero {لا يوجد مستخدمون} one {مستخدم واحد} two {مستخدمان} few {# مستخدمين} many {# مستخدماً} other {# مستخدم}} | {count, plural, =0 {No users} one {# user} other {# users}} |
| users.reactivate | إعادة تفعيل | Reactivate |
| users.self_blocked | لا يمكنك إيقاف حسابك أو تغيير دورك بنفسك. | You can't deactivate your own account or change your own role. |
| users.last_owner_blocked | يجب أن يبقى مالك حساب واحد نشط على الأقل. | There must always be at least one active account owner. |
| users.empty | أنت المستخدم الوحيد حالياً. ادعُ زملاءك ليعملوا معك. | You're the only user so far. Invite colleagues to work with you. |
| users.empty_filter | لا يوجد مستخدمون يطابقون البحث. | No users match your search. |
| action.clear_filters | مسح الفلاتر | Clear filters |
| common.page_of | صفحة {page} من {total} | Page {page} of {total} |

RTL: email column `dir="ltr"`; status badges have dot + text; row menu at inline-end of the row.
A11y: search is `type="search"` with label; filters are labelled `<select>`/combobox; result count announced
politely after filtering (`users.result_count`, `role="status"`); the destructive button is not the default focus in the confirm dialog.

## 3. Roles & permissions matrix — `/admin/roles` (read-only in v1)
Spec §2 roles exist and are tested; custom role builder is out of scope (§11). The screen explains what each role can do.
```
┌ إدارة الشركة › الأدوار والصلاحيات ─────────────────────────────────────────┐
│ ⓘ الأدوار الافتراضية ثابتة في هذه النسخة. لتغيير صلاحيات شخص، غيّر دوره من «المستخدمون». │
│ ⟨ 🔍 بحث في الصلاحيات ⟩   الوحدة ▾                                          │
│ ┌──────────────────────────┬────────┬──────────┬─────────┬──────┬──────┐    │
│ │ الصلاحية                 │ مالك   │ مدير م.ب │ أخصائي  │ مدير │ موظف │    │
│ ├──────────────────────────┴────────┴──────────┴─────────┴──────┴──────┤    │
│ │ ▾ المنصة                                                            │    │
│ │ عرض المستخدمين           │ ✓ الكل │ ✓ الكل   │ —       │ —    │ —    │    │
│ │ إدارة الأدوار            │ ✓ الكل │ —        │ —       │ —    │ —    │    │
│ │ ▾ الطلبات                                                           │    │
│ │ اعتماد الطلبات           │ ✓ الكل │ ✓ الكل   │ ✓ الكل  │ ✓ فريقه│ —  │    │
│ └──────────────────────────────────────────────────────────────────────┘    │
│ عدد المستخدمين لكل دور: مالك 1 · …   (each a link to Users filtered by role) │
└──────────────────────────────────────────────────────────────────────────────┘
```
- Rows = permissions grouped by module (`module.resource.action`), label in ar/en from the backend catalogue;
  the code is shown in small mono LTR text under the label for admins (helps support).
- Cells = granted + default scope text (الكل / الوحدة / فريقه / نفسه) or "—" (not granted). No checkboxes (read-only).
- PLATFORM_ADMIN is not shown (not a tenant role).

| State | Behavior |
|-------|----------|
| Loading | Header row + 10 skeleton rows |
| Empty — search | `roles.empty_filter` |
| Error | Pattern |
| Denied | OWNER only (spec §2: HR_ADMIN has no role management). Others → Denied page |

| Key | Arabic | English |
|-----|--------|---------|
| roles.title | الأدوار والصلاحيات | Roles & permissions |
| roles.readonly_note | الأدوار الافتراضية ثابتة في هذه النسخة. لتغيير صلاحيات شخص، غيّر دوره من صفحة «المستخدمون». | Default roles are fixed in this version. To change what someone can do, change their role on the Users page. |
| roles.search | بحث في الصلاحيات | Search permissions |
| roles.filter.module | الوحدة | Module |
| roles.col.permission | الصلاحية | Permission |
| roles.cell.granted | مسموح · {scope} | Allowed · {scope} |
| roles.cell.denied | غير مسموح | Not allowed |
| roles.users_per_role | عدد المستخدمين لكل دور | Users per role |
| roles.empty_filter | لا توجد صلاحيات تطابق البحث. | No permissions match your search. |
| role.owner / hr_admin / hr_officer / manager / employee | مالك الحساب / مدير الموارد البشرية / أخصائي موارد بشرية / مدير مباشر / موظف | Account owner / HR admin / HR officer / Manager / Employee |
| scope.all / org_unit / team / self | الكل / وحدته التنظيمية / فريقه / نفسه فقط | All / Own org unit / Own team / Self only |

RTL: first (sticky) column is the permission label at inline-start; role columns follow toward inline-end;
horizontal scroll container starts scrolled to inline-start (Chrome/Firefox RTL `scrollLeft` sign differences —
claude-web: use `scrollIntoView` on the first cell, not a numeric `scrollLeft`).
A11y: real `<table>` with `<th scope="col">` per role and `<th scope="row">` per permission; group rows are
`<th colspan scope="rowgroup">`; each cell's text is "مسموح · الكل" / "غير مسموح" visually abbreviated with ✓/—
but the accessible text is the full phrase (visually hidden span). Short header "مدير م.ب" has `abbr`/full name.
At 320 px: the table scrolls inside a labelled region (`role="region" aria-label` + `tabindex="0"`).

## 4. Settings — `/admin/settings`
Spec §7 keys, grouped; each setting shows description + default + "changed" marker. Save per group.
```
┌ إدارة الشركة › الإعدادات ──────────────────────────────────────────────────┐
│ ┌ مجموعات ─────┐ ┌ عام ─────────────────────────────────────────────────┐ │
│ │ • عام         │ │ المنطقة الزمنية                                        │ │
│ │   التاريخ والعرض│ │ تُستخدم لكل الأوقات والتنبيهات في الشركة.              │ │
│ │   أيام العمل  │ │ ⟨ Asia/Riyadh (الرياض) ▾ ⟩   الافتراضي: الرياض         │ │
│ │   الأمان      │ │ ─────────────────────────────────────────────────────  │ │
│ └──────────────┘ │ العملة   ⟨ ريال سعودي SAR ▾ ⟩  الافتراضي ● مُعدَّل [استعادة الافتراضي] │ │
│                  │ …                                                     │ │
│                  │ [ حفظ التغييرات ] [ تجاهل ]   (sticky footer when dirty) │ │
│                  └──────────────────────────────────────────────────────┘ │
└────────────────────────────────────────────────────────────────────────────┘
```
| Group | Settings (spec §7) | Control |
|-------|--------------------|---------|
| عام · General | timezone · currency · default language | select · select · radio ar/en |
| التاريخ والعرض · Dates & display | Hijri/Gregorian display preference (company default; users may override in My account) · digits (Western / Arabic-Indic — design-system §2) | radio (هجري أولاً / ميلادي أولاً / الاثنان) · radio |
| أيام العمل · Working days | work week (week start) · weekend days | select · day chips (multi-select toggle buttons, 7 days, ordered from the company's week start) |
| الأمان · Security | session idle timeout (default 30 min) · absolute session (default 12 h) · MFA policy (README Q2) · password policy (README Q3) | number + unit · number + unit · radio · read-only summary until Q3 |

- Security group changes need a confirm dialog that states the effect (e.g. lowering idle time signs nobody out
  now; applies to new sessions) and are audited (spec §10) + security alert where §9 says so.
- Leaving with unsaved changes → `settings.unsaved_leave` dialog.
- Out-of-range values: server returns allowed range → show under the field.

| State | Behavior |
|-------|----------|
| Loading | Group list + 4 skeleton setting blocks |
| Empty | N/A (settings always have defaults) |
| Error — load | Pattern in the content pane |
| Error — save | Inline alert above the footer; values kept; per-field server errors under fields |
| Denied | Edit: OWNER. HR_ADMIN: read-only (controls disabled + note `settings.readonly`). Others: Denied page |

| Key | Arabic | English |
|-----|--------|---------|
| settings.title | الإعدادات | Settings |
| settings.group.general / dates / workdays / security | عام / التاريخ والعرض / أيام العمل / الأمان | General / Dates & display / Working days / Security |
| settings.default | الافتراضي: {value} | Default: {value} |
| settings.changed | مُعدَّل | Changed |
| settings.reset_default | استعادة الافتراضي | Restore default |
| settings.save | حفظ التغييرات | Save changes |
| settings.discard | تجاهل التغييرات | Discard changes |
| settings.unsaved_leave | لديك تغييرات غير محفوظة. هل تريد الخروج بدون حفظ؟ | You have unsaved changes. Leave without saving? |
| settings.unsaved_leave.stay / leave | البقاء في الصفحة / الخروج بدون حفظ | Stay on page / Leave without saving |
| settings.readonly | يمكنك الاطلاع على الإعدادات فقط. التعديل لمالك الحساب. | You can view settings only. The account owner can change them. |
| settings.timezone / desc | المنطقة الزمنية / تُستخدم لكل الأوقات والتنبيهات في الشركة. | Time zone / Used for all times and alerts in the company. |
| settings.currency / desc | العملة / عملة الرواتب والمبالغ في الشركة. | Currency / Currency for salaries and amounts in the company. |
| settings.language / desc | اللغة الافتراضية / لغة الواجهة للمستخدمين الجدد ورسائل البريد. ويمكن لكل مستخدم تغيير لغته. | Default language / Interface language for new users and emails. Each user can change their own. |
| settings.calendar / desc | عرض التاريخ / كيف تظهر التواريخ افتراضياً. ويمكن لكل مستخدم تغيير تفضيله. | Date display / How dates appear by default. Each user can change their preference. |
| settings.calendar.hijri_first / gregorian_first / both | الهجري أولاً / الميلادي أولاً / الاثنان معاً | Hijri first / Gregorian first / Both |
| settings.digits / western / arabic_indic | شكل الأرقام / 0123 / ٠١٢٣ | Digits / 0123 / ٠١٢٣ |
| settings.week_start / desc | بداية الأسبوع / أول يوم في أسبوع العمل. | Week starts on / The first day of the working week. |
| settings.weekend / desc | أيام العطلة الأسبوعية / الأيام التي لا تُحسب أيام عمل. | Weekend days / Days that don't count as working days. |
| settings.idle / desc | مهلة عدم النشاط / يتم تسجيل الخروج تلقائياً بعد هذه المدة بدون نشاط. | Inactivity timeout / Users are signed out automatically after this long without activity. |
| settings.absolute / desc | الحد الأقصى للجلسة / مدة الجلسة القصوى حتى مع النشاط. | Maximum session length / The longest a session can last, even when active. |
| settings.mfa / desc | سياسة التحقق بخطوتين / من يُلزَم بالتحقق بخطوتين. مالك الحساب ومدير الموارد البشرية ملزَمان دائماً. | Two-step verification policy / Who must use two-step verification. Account owners and HR admins always must. |
| settings.security.confirm | هذا التغيير يطبَّق على الجلسات الجديدة، وسيُسجَّل في سجل التدقيق. | This change applies to new sessions and is recorded in the audit log. |
| unit.minutes / hours | {n, plural, one {دقيقة} two {دقيقتان} few {# دقائق} many {# دقيقة} other {# دقيقة}} / {n, plural, one {ساعة} two {ساعتان} few {# ساعات} many {# ساعة} other {# ساعة}} | {n, plural, one {# minute} other {# minutes}} / {n, plural, one {# hour} other {# hours}} |

RTL: at ≥ 1024 px the group list is a narrow column at inline-start of the content area (right in RTL, after the
side nav, separated by a divider and a heading so it doesn't read as a second app nav); below 1024 px it becomes tabs.
Timezone ids (`Asia/Riyadh`) LTR-isolated. Weekend chips order follows the week start, reading in RTL.
A11y: each setting is a `<fieldset>`/labelled control with the description in `aria-describedby`; "مُعدَّل" marker
is text; sticky save footer does not cover the focused field (2.4.11 — add scroll-padding-bottom).

## 5. Audit log — `/admin/audit`
Spec §4 filters: actor / entity / date. Spec §10 events. Append-only — no edit/delete anywhere.
```
┌ إدارة الشركة › سجل التدقيق ─────────────────────────────────────────────────┐
│ المنفّذ ⟨▾ ⟩  نوع السجل ⟨▾ ⟩  العملية ⟨▾ ⟩  من ⟨📅⟩ إلى ⟨📅⟩  [ تطبيق ] [ مسح ] │
│ الوقت                         المنفّذ             العملية            السجل               │
│ 03 ديسمبر 2026 · 9:14 ص       نورة (تجريبي)      تغيير دور          مستخدم: invitee@… › │
│ 02 ديسمبر 2026 · 11:02 م       النظام              فشل تسجيل دخول     —                 › │
│ …                                                           [ تحميل المزيد ]       │
└──────────────────────────────────────────────────────────────────────────────┘
 Detail drawer:
  العملية · الوقت (هجري + ميلادي) · المنفّذ · عنوان IP · رمز المرجع (request_id)
  ┌ التغييرات ─────────────────────────────┐
  │ الحقل        قبل            بعد        │
  │ الدور        أخصائي م.ب     مدير م.ب   │
  │ رقم الهوية   •••• (مُتلَف نظامياً)       │
  └────────────────────────────────────────┘
```
- Default range: last 7 days. Newest first. Cursor pagination ("تحميل المزيد"), not page numbers (append-only, large).
- Actor "النظام" for jobs; actor link opens the user in Users (if permitted).
- Encrypted PII in before/after (ADR-0013): shown only with permission; shredded → `audit.value.shredded` (never an error).
- Timestamps: tenant timezone, both calendars per preference; precise time with seconds in the drawer.

| State | Behavior |
|-------|----------|
| Loading | Table skeleton 10 rows; filters stay usable |
| Empty — range | `audit.empty` (+ suggestion to widen dates) |
| Error | Pattern |
| Denied | OWNER + HR_ADMIN read (spec §2 intent); others → Denied. Whether viewing the log is itself audited = open question Q6 for claude-security (no visible notice designed) |

| Key | Arabic | English |
|-----|--------|---------|
| audit.title | سجل التدقيق | Audit log |
| audit.subtitle | كل تغيير مهم في الشركة: من نفّذه، ومتى، وما الذي تغيّر. السجل لا يمكن تعديله أو حذفه. | Every important change in the company: who made it, when, and what changed. The log can't be edited or deleted. |
| audit.filter.actor / entity / action / from / to | المنفّذ / نوع السجل / العملية / من تاريخ / إلى تاريخ | Actor / Record type / Action / From / To |
| action.apply | تطبيق | Apply |
| audit.col.time / actor / action / record | الوقت / المنفّذ / العملية / السجل | Time / Actor / Action / Record |
| audit.actor.system | النظام | System |
| audit.load_more | تحميل المزيد | Load more |
| audit.detail.changes | التغييرات | Changes |
| audit.detail.before / after | قبل / بعد | Before / After |
| audit.detail.ip / ref | عنوان IP / رمز المرجع | IP address / Reference code |
| audit.value.hidden | مخفي (يتطلب صلاحية) | Hidden (needs permission) |
| audit.value.shredded | مُتلَف نظامياً | Destroyed per retention rules |
| audit.empty | لا توجد عمليات في هذه الفترة. جرّب توسيع نطاق التاريخ. | No activity in this period. Try a wider date range. |
| audit.action.login_success / login_failed / mfa_enabled / mfa_reset / recovery_code_used | تسجيل دخول / فشل تسجيل دخول / تفعيل التحقق بخطوتين / إعادة ضبط التحقق بخطوتين / استخدام رمز استرداد | Signed in / Sign-in failed / Two-step verification on / Two-step verification reset / Recovery code used |
| audit.action.user_invited / user_deactivated / user_reactivated / role_changed | دعوة مستخدم / إيقاف مستخدم / إعادة تفعيل مستخدم / تغيير دور | User invited / User deactivated / User reactivated / Role changed |
| audit.action.setting_changed / entity_changed / secret_created / secret_read / secret_revoked | تغيير إعداد / تعديل كيان نظامي / إنشاء مفتاح ربط / قراءة مفتاح ربط / إلغاء مفتاح ربط | Setting changed / Legal entity changed / Connection secret created / Connection secret read / Connection secret revoked |

RTL: before/after table: "قبل" at inline-start, "بعد" next (reading order = time order in both languages).
IP, request_id, emails LTR-isolated, mono font, copy button on request_id.
A11y: rows are links/buttons opening the drawer (one tab stop per row, Enter opens); drawer is a dialog with
heading = action + time; date filters use the shared Hijri+Gregorian date picker (design-system §3) with typed
input allowed (not picker-only); "تحميل المزيد" moves focus to the first new row.
