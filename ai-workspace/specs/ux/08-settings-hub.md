# 08 — Settings hub: one searchable place for every company setting

> Card T-0146 · Status: DRAFT v1.0 for build (claude-ux, 2026-12-12) · Conventions, states, terms: README.md
> Builds on 02-company-admin.md §4 (key/value settings page — its controls, copy and states stay valid inside a
> section page). Sources: `tenancy::settings` (22 keys, groups GENERAL · DATES · WORK_DAYS · SECURITY · LEAVE ·
> TODAY · PAYROLL · ALERTS, + DISCIPLINE from T-0142), contract `/v1/tenancy/*`, existing admin routes in
> `web/src/modules/*/paths.ts`. Our own design (CONSTRAINTS rule 20). **[A#]** assumption · **[D#]** decision (§8).

## 0. Who uses it, for what job
| Person | Job | Where |
|--------|-----|-------|
| Account owner / HR admin | "Where do I change X?" — find any setting in seconds by typing a word (incl. everyday words: الويكند، البصمة، السماحية) | §1 search |
| HR admin | Set the company up on day one, in a sensible order, and see what is still on defaults | §1 cards, §3 setup checklist |
| Module owner (attendance officer, payroll officer) | Change only the settings of his module, without seeing the others | §2 per-section permission |
| Owner / auditor | See what changed, by whom, when; put one setting back to default | §2 history + reset |

Today: settings are spread over `/admin/settings` (one page), `/admin/alerts`, `/admin/company`, `/admin/users`,
`/admin/request-types`, `/admin/letter-templates`, `/admin/time`, `/discipline/table`, leave types, EOS rules, GOSI
rates, holidays — with no single entry and no search.

---

## 1. Hub — `/admin/settings` (side nav: one item «الإعدادات» for everyone who may open at least one section)
```
┌ الإعدادات ──────────────────────────────────────────────────────────────────────────────┐
│ ⟨ 🔍 ابحث في الإعدادات… مثلاً: أيام الراحة، السماحية، مدة الجلسة ⟩            [ / ]        │
│ آخر ما فتحته: أنماط الدوام · أنواع الإجازات · الأدوار والصلاحيات                           │
│ ▌ إعداد الشركة: 6 من 9 خطوات مكتملة   [ متابعة الإعداد ]                                   │
│                                                                                          │
│ الشركة والهيكل                                                                            │
│ ┌ ملف الشركة والكيانات ┐ ┌ الهيكل التنظيمي ┐ ┌ المسميات الوظيفية ┐                         │
│ │ الاسم، الشعار، السجلات │ │ 14 وحدة           │ │ 32 مسمى            │                         │
│ │ عُدّل 03 ديسمبر · سارة │ │                   │ │                    │                         │
│ └───────────────────────┘ └───────────────────┘ └────────────────────┘                         │
│ الوقت والحضور والإجازات                                                                    │
│ ┌ عام والتاريخ ┐ ┌ أسبوع العمل والتقويم ┐ ┌ أنماط الدوام ┐ ┌ قواعد الحضور ┐ ┌ الإجازات ┐ …    │
│ الرواتب والمستحقات                                                                          │
│ ┌ قواعد الرواتب ┐ ┌ مكوّنات الأجر والتأمينات ┐ ┌ نهاية الخدمة ┐                              │
│ الإجراءات والنماذج                                                                          │
│ ┌ أنواع الطلبات والموافقات ┐ ┌ المخالفات والجزاءات ┐ ┌ قوالب الخطابات ┐ ┌ العهد ┐             │
│ الأمان والتنبيهات                                                                           │
│ ┌ المستخدمون ┐ ┌ الأدوار والصلاحيات ┐ ┌ الدخول والأمان ┐ ┌ التنبيهات ┐ ┌ سجل التدقيق ┐        │
└──────────────────────────────────────────────────────────────────────────────────────────┘
```
| Control | Choices / default | Does | Who |
|---------|-------------------|------|-----|
| Search ⟨🔍⟩ | free text, Arabic or English, typo-tolerant on letter forms (أ/إ/ا، ة/ه، ى/ي) and synonyms (§6.2) | shows a results list under the box (combobox + listbox), grouped «أقسام» / «إعدادات»; ↑↓ to move, Enter opens | any hub user; results only from visible sections |
| Shortcut «/» | focuses search (not when typing in a field) | — | — |
| «آخر ما فتحته» | last 5 sections this user opened (browser storage, try/catch, hidden if empty) | link | — |
| Setup bar | shown until all checklist steps are done or the owner hides it («إخفاء») | §3 | owner, hr_admin |
| Section card | title · one-line purpose · status line (count or «على الإعدادات الافتراضية» / «{n} معدَّلة») · last change "عُدّل {date} · {name}" | opens the section | section read permission (§2.1) |
Cards a user may not read are **not shown** (no greyed cards, no counts). Sections that are not built yet are not
shown either — no dead ends **[D1]**.
Result row content: «{setting label}» + breadcrumb «{section} › {group}»; Enter → section page scrolled to the
setting, which gets a 2 s highlight (no motion when `prefers-reduced-motion`) and **focus** on its control.
No results: `hub.search.none` + «اقتراحات: …» (3 popular sections).
States: Loading = card skeletons per cluster · Error = pattern · Denied = pattern (user sees no section at all) ·
Empty = impossible for owner/hr_admin.
Mobile 390: search sticky at the top; clusters become accordions (first open); cards become one-line rows (title +
status) with a chevron; setup bar becomes a compact row with a progress ring + text.

## 2. Sections
### 2.1 Section map (what each card opens, who may read / change it, whether it exists today)
| Cluster | Section (card title) | Opens | Read | Change | Today |
|---------|----------------------|-------|------|--------|-------|
| الشركة والهيكل | ملف الشركة والكيانات | `/admin/company` | platform.company.read | platform.company.update | exists |
| | الهيكل التنظيمي | `/people/org` | people.employee.read | people.employee.write | exists |
| | المسميات الوظيفية | `/people/positions` | people.employee.read | people.employee.write | exists |
| الوقت والحضور والإجازات | عام والتاريخ | `/admin/settings/general` (keys GENERAL + DATES) | platform.settings.read | platform.settings.update | exists (as group) |
| | أسبوع العمل والتقويم | `/admin/settings/calendar` (keys WORK_DAYS + Ramadan dates + link to official holidays) | platform.settings.read | platform.settings.update | partly (holidays page exists under leave) |
| | أنماط الدوام | `/admin/time/patterns` (spec 07) | time.attendance.read | time.shift.manage | exists (old form), new in T-0144 |
| | قواعد الحضور | `/admin/settings/attendance` (late deduction, late allowance, notify on publish; link to special cases) | platform.settings.read | time.shift.manage **[D2]** | keys exist under PAYROLL; page new |
| | الإجازات | `/admin/settings/leave` (carry-over key + link to leave types + holidays) | leave.request.read | leave.type.manage | key exists; page new |
| الرواتب والمستحقات | قواعد الرواتب | `/admin/settings/payroll` (payroll keys not moved to attendance) | payroll.run.read | payroll.component.manage | group exists |
| | مكوّنات الأجر والتأمينات | existing payroll pages (GOSI rates) | payroll.run.read | payroll.component.manage | exists |
| | نهاية الخدمة | EOS rules page | eos.settlement.read | eos.rule.manage | exists |
| الإجراءات والنماذج | أنواع الطلبات والموافقات | `/admin/request-types` (spec 10) | approvals.type.read | approvals.type.manage | exists, extended in T-0147 |
| | المخالفات والجزاءات | `/admin/settings/discipline` (procedure keys, spec 09 §6) + link `/discipline/table` | discipline.violation.read | discipline.rule.manage | table exists; keys from T-0142/T-0143 |
| | قوالب الخطابات | `/admin/letter-templates` | letters.template.read | letters.template.manage | exists |
| | العهد | `/custody/assets` | custody.asset.read | custody.asset.manage | exists |
| الأمان والتنبيهات | المستخدمون | `/admin/users` | platform.user.read | platform.role.assign | exists |
| | الأدوار والصلاحيات | `/admin/roles` (spec 06) | platform.role.read | platform.role.manage | new in T-0145 |
| | الدخول والأمان | `/admin/settings/security` (SECURITY keys) | platform.settings.read | platform.settings.update | exists (as group) |
| | التنبيهات | `/admin/alerts` (ALERTS + TODAY keys) | platform.settings.read | platform.settings.update | exists |
| | سجل التدقيق | `/admin/audit` | platform.audit.read | — | exists |
Not shown until built (later cards): الحقول الإضافية (T-0151) · أنواع الوثائق (T-0151) · مجموعات الرواتب (T-0150) ·
خطط إخلاء الطرف (T-0152) · الربط والتكاملات (Phase 3). Each later card adds its row to this table.

### 2.2 Key/value section page — `/admin/settings/:section`
Same controls, copy and states as 02 §4 (label, description, control, «الافتراضي: …», «مُعدَّل», «استعادة الافتراضي»,
sticky save bar, unsaved guard, security confirm), plus:
| Addition | Detail |
|----------|--------|
| Page header | breadcrumb «الإعدادات › {section}» · [سجل التغييرات] · «يتحكم بهذه الإعدادات: {permission label}» (small, helps the owner give access) |
| Per-setting "used by" line | e.g. under «أيام الراحة الأسبوعية»: "تؤثر على: احتساب أيام الإجازة، جدول الدوام الافتراضي، لوحة اليوم" (static map, §6.3) |
| Per-setting last change | "آخر تعديل: 03 ديسمبر 2026 · سارة — اسم تجريبي" (from audit) |
| Save review dialog | lists each change "{label}: {before} ← {after}" (arrow follows reading order) + "تؤثر على: …"; one confirm button «حفظ {n} تغييرات» |
| [سجل التغييرات] | drawer: audit events `tenancy.setting.update` / `security_alert.setting.update` for this section's keys, newest first; before/after; filter by setting |
| Read-only mode | user has read but not change permission → controls rendered as text values, no save bar, note `settings.readonly_by` naming the permission |
| Links to managed lists | a section can end with link rows ("أنواع الإجازات ›", "العطل الرسمية ›") so lists and keys live together |

### 2.3 New / moved keys shown in wave-1 sections (all exist in code or are specified by sibling specs)
| Section | Key | Control | Source |
|---------|-----|---------|--------|
| عام والتاريخ | general.timezone, general.currency, general.default_language, display.calendar, display.digits, company.display_name_ar/en | as 02 §4 | exists |
| أسبوع العمل والتقويم | work.week_start, work.weekend_days, work.weekly_hours | as 02 §4 | exists |
| | work.ramadan_ranges | table: السنة الهجرية · من · إلى (civil dates) [+ إضافة سنة]; help: "تُستخدم لأوقات رمضان في أنماط الدوام" | spec 07 |
| | (link) العطل الرسمية › | to the holidays list | exists (`/v1/leave/holidays`) |
| قواعد الحضور | payroll.late_deduction, payroll.late_allowance_minutes | as today | exists (moved here in the UI only; key names unchanged) |
| | time.notify_on_publish | switch | spec 07 |
| | (link) حالات خاصة › | spec 07 §6 | — |
| الإجازات | leave.annual_carry_over_max_days | number | exists |
| | (links) أنواع الإجازات › · العطل الرسمية › | — | exists |
| قواعد الرواتب | remaining PAYROLL keys | — | exists |
| المخالفات والجزاءات | discipline.statement_window_days (+ keys of spec 09 §6) | number | T-0142 / spec 09 |
| الدخول والأمان | security.* | as 02 §4 | exists |
| التنبيهات | alerts.*, today.show_birthdays | as today's `/admin/alerts` | exists |

## 3. Setup checklist — drawer from the hub's setup bar
Ordered steps; each shows done ✓ (server-computed), a one-line why, and [فتح]:
1. ملف الشركة والكيان النظامي الأول · 2. أسبوع العمل وأيام الراحة · 3. العطل الرسمية لهذا العام · 4. الهيكل التنظيمي (≥ 1
وحدة) · 5. نمط دوام افتراضي · 6. أنواع الإجازات (مراجعة) · 7. مكوّنات الأجر ونسب التأمينات · 8. دعوة المستخدمين وتعيين
الأدوار (≥ 2 users) · 9. التحقق بخطوتين لكل المديرين.
«تم» is computed from data (not ticked by hand), so it never lies. [إخفاء القائمة] stores a company setting
`setup.checklist_hidden` (owner only). Mobile: full-screen sheet.

## 4. Effects elsewhere
- Side nav: the separate admin entries (company, users, request types, letter templates, alerts, time admin) move
  under «الإعدادات»; their routes stay the same (deep links keep working) **[D3]**.
- Every section page keeps its own permission; the hub never grants anything.
- AI assistant (Phase 7) will answer "where is X" from the same search index (§6.2) — one source.

## 5. Data, API and permissions
### 5.1 Exists today
`GET /v1/tenancy/settings` (every key + default + group), `PATCH /v1/tenancy/settings` (all-or-none, `value:null` =
default, audited per key), `GET/PATCH /v1/alerts/settings`, permissions `platform.settings.read/update`, audit filter
by `action` and `entity_type`.

### 5.2 Missing — exact changes
| Change | Detail |
|--------|--------|
| Per-group change permission **[D2]** | tenancy crate maps each key group to a change permission: GENERAL, DATES, WORK_DAYS, SECURITY, ALERTS, TODAY → `platform.settings.update`; LEAVE → `leave.type.manage`; PAYROLL → `payroll.component.manage`; new ATTENDANCE group (late_deduction, late_allowance_minutes, time.notify_on_publish) → `time.shift.manage`; DISCIPLINE → `discipline.rule.manage`. PATCH checks per key; 403 field error `changes[i].key` NOT_ALLOWED. Read stays `platform.settings.read` **or** the group's change permission (so a payroll officer can open his section). No new codes. |
| Setting group move | `payroll.late_deduction`, `payroll.late_allowance_minutes` → group ATTENDANCE (keys unchanged; contract enum `SettingGroup` + ATTENDANCE) |
| Meta per key | `GET /v1/tenancy/settings` items gain `is_default`, `changed_at`, `changed_by` (`{membership_id, display_name}`) — read from the latest audit event of the key, no new column (0008 rule: who-changed lives in audit) |
| Hub summary | `GET /v1/settings/hub` → `[{section, changed_count, last_changed_at, last_changed_by, list_count?}]` only for sections the caller may read; `list_count` for list sections (org units, positions, patterns, request types…) through each module's public count function |
| Setup checklist | `GET /v1/settings/setup` → `[{step, done}]` computed (company/entity exists, weekend set, holidays for current Hijri+Gregorian year ≥ 1, org units ≥ 1, default pattern exists, leave types reviewed flag, GOSI rates exist, users ≥ 2, MFA policy ALL_USERS or every admin enrolled) |
| New keys | `work.ramadan_ranges` (object), `time.notify_on_publish` (boolean, default true), `setup.checklist_hidden` (boolean, default false), discipline keys from spec 09 §6 |
| Search index | static, in web i18n (no API): every section + key label + synonyms (§6.2); a web test asserts every key returned by `GET /v1/tenancy/settings` has an index entry and a label |

## 6. Copy and search
### 6.1 Copy (Arabic first)
| Key | Arabic | English |
|-----|--------|---------|
| hub.title | الإعدادات | Settings |
| hub.search.placeholder | ابحث في الإعدادات… مثلاً: أيام الراحة، السماحية، مدة الجلسة | Search settings… e.g. rest days, grace, session length |
| hub.search.label | البحث في الإعدادات | Search settings |
| hub.search.group.sections / settings | أقسام / إعدادات | Sections / Settings |
| hub.search.none | لا توجد نتيجة لـ «{q}». جرّب كلمة أخرى. | Nothing found for "{q}". Try another word. |
| hub.search.suggest | اقتراحات: | Suggestions: |
| hub.recent | آخر ما فتحته | Recently opened |
| hub.cluster.company / time / pay / processes / security | الشركة والهيكل / الوقت والحضور والإجازات / الرواتب والمستحقات / الإجراءات والنماذج / الأمان والتنبيهات | Company and structure / Time, attendance and leave / Pay and entitlements / Processes and templates / Security and alerts |
| hub.card.defaults | على الإعدادات الافتراضية | On default settings |
| hub.card.changed | {n, plural, one {إعداد واحد معدَّل} two {إعدادان معدَّلان} few {# إعدادات معدَّلة} many {# إعداداً معدَّلاً} other {# إعداد معدَّل}} | {n, plural, one {# setting changed} other {# settings changed}} |
| hub.card.last_change | عُدّل {date} · {name} | Changed {date} · {name} |
| hub.card.units | {n, plural, zero {لا وحدات} one {وحدة واحدة} two {وحدتان} few {# وحدات} many {# وحدة} other {# وحدة}} | {n, plural, =0 {No units} one {# unit} other {# units}} |
| hub.card.positions | {n, plural, zero {لا مسميات} one {مسمى واحد} two {مسميان} few {# مسميات} many {# مسمى} other {# مسمى}} | {n, plural, =0 {No job titles} one {# job title} other {# job titles}} |
| hub.section.company / org / positions / general / calendar / patterns / attendance / leave / payroll / pay_components / eos / request_types / discipline / letters / custody / users / roles / security / alerts / audit | ملف الشركة والكيانات / الهيكل التنظيمي / المسميات الوظيفية / عام والتاريخ / أسبوع العمل والتقويم / أنماط الدوام / قواعد الحضور / الإجازات / قواعد الرواتب / مكوّنات الأجر والتأمينات / نهاية الخدمة / أنواع الطلبات والموافقات / المخالفات والجزاءات / قوالب الخطابات / العهد / المستخدمون / الأدوار والصلاحيات / الدخول والأمان / التنبيهات / سجل التدقيق | Company and entities / Org structure / Job titles / General and dates / Work week and calendar / Work patterns / Attendance rules / Leave / Payroll rules / Pay components and GOSI / End of service / Request types and approvals / Violations and penalties / Letter templates / Custody / Users / Roles and permissions / Sign-in and security / Alerts / Audit log |
| hub.section.*.desc (one per section) | e.g. calendar: «أول يوم في الأسبوع، أيام الراحة، تواريخ رمضان والعطل الرسمية.» · attendance: «كيف يُعامَل التأخير والبصمة الناقصة، وإشعار الموظفين بالجدول.» · discipline: «مهل الإفادة والاعتراض وجدول المخالفات.» (claude-web: one line per section, same tone, ≤ 70 chars) | e.g. "Week start, rest days, Ramadan dates and public holidays." |
| hub.setup.bar | إعداد الشركة: {done} من {total} خطوات مكتملة | Company setup: {done} of {total} steps done |
| hub.setup.continue / hide | متابعة الإعداد / إخفاء القائمة | Continue setup / Hide checklist |
| hub.setup.step.1…9 | ملف الشركة والكيان النظامي الأول / أسبوع العمل وأيام الراحة / العطل الرسمية لهذا العام / الهيكل التنظيمي / نمط دوام افتراضي / مراجعة أنواع الإجازات / مكوّنات الأجر ونسب التأمينات / دعوة المستخدمين وتعيين الأدوار / التحقق بخطوتين لكل المديرين | Company profile and first legal entity / Work week and rest days / This year's public holidays / Org structure / A default work pattern / Review leave types / Pay components and GOSI rates / Invite users and assign roles / Two-step verification for all admins |
| settings.history | سجل التغييرات | Change history |
| settings.controlled_by | يتحكم بهذه الإعدادات من لديه صلاحية: {permission} | Changed by people with: {permission} |
| settings.readonly_by | يمكنك الاطلاع فقط. التعديل يحتاج صلاحية «{permission}». | View only. Changing needs the "{permission}" permission. |
| settings.used_by | تؤثر على: {list} | Affects: {list} |
| settings.last_change | آخر تعديل: {date} · {name} | Last changed: {date} · {name} |
| settings.review.title | مراجعة التغييرات | Review changes |
| settings.review.line | {label}: {before} ← {after} | {label}: {before} → {after} |
| settings.review.save | {n, plural, one {حفظ تغيير واحد} two {حفظ تغييرين} few {حفظ # تغييرات} many {حفظ # تغييراً} other {حفظ # تغيير}} | {n, plural, one {Save # change} other {Save # changes}} |
| settings.ramadan.title / year / from / to / add | تواريخ رمضان / السنة الهجرية / من / إلى / إضافة سنة | Ramadan dates / Hijri year / From / To / Add year |
| settings.ramadan.help | تُستخدم لأوقات رمضان في أنماط الدوام، للموظفين المحددين فقط. | Used for Ramadan hours in work patterns, for marked employees only. |
| settings.notify_publish / desc | إشعار الموظفين عند نشر جدول الدوام / يصل للموظف إشعار داخل النظام عند تغيّر دوامه. | Notify employees when a roster is published / Employees get an in-app notice when their schedule changes. |
Note on `settings.review.line`: in Arabic the arrow «←» points from the old value (right) to the new (left), i.e.
reading order; English uses «→». Values are wrapped in `<bdi>`.

### 6.2 Search synonyms (index entries; Arabic first, then English)
| Target | Also matches |
|--------|--------------|
| work.weekend_days | الويكند، العطلة الأسبوعية، الإجازة الأسبوعية، أيام الراحة، weekend, days off |
| work.week_start | بداية الأسبوع، أول يوم، week start |
| patterns | الدوام، الشفت، الورديات، المناوبات، أوقات العمل، shifts, schedule |
| attendance rules / late keys | التأخير، السماحية، البصمة، الخصم على التأخير، late, grace, punch |
| leave | الإجازات، الرصيد، الترحيل، annual leave, carry over |
| holidays | العطل الرسمية، الأعياد، اليوم الوطني، public holidays, Eid |
| security.session_* | الجلسة، تسجيل الخروج التلقائي، المهلة، session, timeout |
| security.mfa_policy | التحقق بخطوتين، رمز التحقق، الحماية، 2FA, MFA |
| roles | الصلاحيات، الأدوار، من يرى، permissions, access |
| request types | الطلبات، النماذج، مسار الموافقة، الاعتماد، workflow, approvals |
| discipline | المخالفات، الجزاءات، الإنذار، الخصم، الاعتراض، penalties, violations |
| alerts | التنبيهات، الإشعارات، التذكير، notifications, reminders |
| payroll | الرواتب، المسير، الخصومات، البدلات، payroll |
| eos | نهاية الخدمة، المكافأة، الاستقالة، end of service, gratuity |
Normalisation before matching: remove tashkeel and tatweel; أ إ آ → ا; ة → ه; ى → ي; lower-case Latin.

### 6.3 "Affects" map (static, per key)
| Key | تؤثر على |
|-----|---------|
| work.weekend_days | احتساب أيام الإجازة · الدوام الافتراضي · لوحة اليوم |
| work.week_start | عرض الأسابيع في جدول الدوام والتقارير |
| work.ramadan_ranges | أوقات رمضان في أنماط الدوام |
| payroll.late_deduction / late_allowance_minutes | خصم التأخير في مسير الرواتب |
| leave.annual_carry_over_max_days | رصيد الإجازة السنوية في بداية السنة |
| security.session_idle_minutes / absolute | الجلسات الجديدة لكل المستخدمين |
| security.mfa_policy | تسجيل الدخول لكل المستخدمين المعنيين |
| alerts.* | تنبيهات لوحة اليوم والإشعارات |
| discipline.statement_window_days | مهلة إفادة الموظف في المخالفات الجديدة فقط |

## 7. RTL, accessibility, mobile
- Search = WAI-ARIA combobox (input + listbox, `aria-activedescendant`), results announced "{n} نتائج" politely.
- Cards are links (`<a>`), whole card clickable, one tab stop each; status lines are text.
- Highlight on arrival respects reduced motion; focus moves to the control (2.4.3), not just scroll.
- 390 px: one column, accordions per cluster (buttons with `aria-expanded`), search sticky, 44 px rows.
- 320 px reflow without horizontal scroll; breadcrumb wraps.

## 8. Decisions for claude-orch to check
| # | Decision | Why |
|---|----------|-----|
| D1 | The hub shows only sections that exist and that the user may read — no "coming soon" cards, no greyed cards | No dead ends; counts of hidden sections would leak |
| D2 | Change rights per setting group map to existing module permissions (no new codes); late-deduction keys move to a new ATTENDANCE group | Gives each module owner his own section like the parity target, without inventing codes |
| D3 | Existing admin routes stay; the hub links to them; side nav groups them under «الإعدادات» | No broken deep links, smaller build |
| D4 | Setup checklist is computed from data, never ticked by hand | A checklist that can lie is worse than none |
| D5 | Search is client-side over a static index + synonyms | No API cost; same index reused by the assistant later |

## 9. Acceptance checks
1. Typing «الويكند» shows «أيام الراحة الأسبوعية» first; Enter opens «أسبوع العمل والتقويم» with focus on that control.
2. A user with only `payroll.component.manage` sees the hub with exactly the pay cards, may change payroll keys, and
   PATCH on `work.weekend_days` returns 403 NOT_ALLOWED for that key.
3. Cards hide for sections the user cannot read; the hub page shows no count of hidden ones.
4. Each key section shows default / changed / last changed (name + date) and the history drawer lists audit events
   for that section only.
5. Save review lists every change with before → after; security changes still raise the security alert.
6. Setup checklist turns step 3 done only when at least one holiday exists for the current year.
7. Every key in `GET /v1/tenancy/settings` has an Arabic label, a description and a search entry (web test).
8. 390 px: accordions + sticky search; 320 px reflow; keyboard-only search and navigation; Arabic and English.
