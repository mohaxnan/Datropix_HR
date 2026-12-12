# 06 — Roles & permissions (editable): roles, permission tree with reach per grant, user access, "who can", change log

> Card T-0145 · Status: DRAFT v1.0 for build (claude-ux, 2026-12-12) · Conventions, states, terms: README.md
> Replaces 02-company-admin.md §3 (read-only matrix). Where this file and 02 §3 disagree, this file wins.
> Sources: migration 0009 (roles, role_permissions, membership_roles scope), `access` crate (registry, 5 default roles),
> contract `/v1/access/*`, every permission code in migrations 0015–0029. Design is our own (CONSTRAINTS rule 20).
> Assumptions are marked **[A#]**; decisions for claude-orch to check are marked **[D#]** and listed in §9.

## 0. Who uses it, for what job
| Person | Job to be done | Where |
|--------|----------------|-------|
| Account owner | Build a custom role ("branch supervisor", "read-only auditor"), decide who may touch payroll | §1, §2, §3 |
| HR admin (if given `platform.role.manage`) | Same, inside the permissions they hold themselves | §1–§3 |
| HR admin / owner | Give a person a role for the right part of the company; see everything one person can do and why | §4, §5 |
| Owner, auditor | Answer "who can lock payroll / see salaries?" in one step | §6 |
| Owner, auditor | See who changed which role, when, before/after | §2 tab «السجل», §7 |

Nav: إدارة الشركة › «الأدوار والصلاحيات» (`/admin/roles`). From a user row in «المستخدمون» → «صلاحيات المستخدم».

## 0.1 The model in one paragraph (what the screens must make obvious)
A **role** is a named set of **grants**. Each grant = one permission + a **reach** (مدى الصلاحية): «نفسه فقط» (SELF),
«فريقه» (TEAM = the person's own reports), or «حسب التعيين» (ASSIGNED = whatever reach the role was given to this
person). A person gets a role through an **assignment** with an **assignment reach**: كل الشركة / كيان نظامي /
وحدة تنظيمية (and its sub-units) / فريقه / نفسه فقط. **What a person can actually reach = the overlap of the grant
reach and the assignment reach** (e.g. grant «فريقه» + assignment «كيان نظامي: الرياض» = his own reports who are in
the Riyadh entity). Permissions that are not about people (settings, catalogs, templates) have no reach: «على مستوى
الشركة». Several roles add up (union). There is no "deny" grant. **[D1]**

---

## 1. Roles list — `/admin/roles`
```
┌ إدارة الشركة › الأدوار والصلاحيات ──────────────────────── [ + دور جديد ] [ من يملك صلاحية…؟ ] ┐
│ ⟨ 🔍 ابحث باسم الدور أو صلاحية ⟩   النوع ▾ (الكل / أساسية / مخصّصة)   [ مقارنة دورين ]          │
│ ┌──────────────────────────────────────────────────────────────────────────────────────────┐ │
│ │ مدير الموارد البشرية   أساسي · معدَّل      ٤ مستخدمين                                    ›│ │
│ │ الموظفون ▰▰▰▰▱  الحضور ▰▰▰▰▰  الإجازات ▰▰▰▰▰  الرواتب ▰▰▱▱▱  المخالفات ▰▰▰▱▱  …كل الوحدات│ │
│ ├──────────────────────────────────────────────────────────────────────────────────────────┤ │
│ │ مدقق (للاطلاع فقط) (مثال تجريبي)   مخصّص · أنشأه: سارة — اسم تجريبي · 03 ديسمبر 2026  ١ مستخدم ›│ │
│ │ اطلاع فقط على 14 وحدة · لا تعديل                                                           │ │
│ └──────────────────────────────────────────────────────────────────────────────────────────┘ │
│ ⓘ 3 صلاحيات جديدة أضيفت للنظام ولم تُراجَع في الأدوار المعدَّلة. [ مراجعة ]                    │
└───────────────────────────────────────────────────────────────────────────────────────────────┘
```
| Control | Choices / default | Does / opens | Who | Affects |
|---------|-------------------|--------------|-----|---------|
| Search | free text; matches role name (ar/en) **and** permission label/code | filters rows; a permission match shows the matching grant under the row ("يتضمّن: اعتماد مسير الرواتب") | `platform.role.read` | — |
| النوع ▾ | الكل (default) / أساسية / مخصّصة | filter | read | — |
| [+ دور جديد] | — | §3 dialog | `platform.role.manage` (hidden otherwise) | — |
| [من يملك صلاحية…؟] | — | §6 page | read + `platform.user.read` | — |
| [مقارنة دورين] | — | §2.5 compare view (pick 2 roles) | read | — |
| Row | — | §2 role page | read | — |
| Module coverage bar (per module) | 0–5 filled blocks = share of that module's permissions granted; text after it for screen readers: "الحضور: 4 من 5" | none (summary) | read | — |
| «…كل الوحدات» | — | expands the row to show every module's bar (not a "+N" chip: nothing is hidden behind a click on the role page) | read | — |
| Badge «معدَّل» | shown when a default role's grants differ from the shipped defaults | — | — | — |
| Banner «صلاحيات جديدة…» | shown when a release added permission codes that customized roles did not review | [مراجعة] → §2 with filter "جديدة" | manage | — |

Sort: default roles first in fixed order (owner, hr_admin, hr_officer, manager, employee), then custom roles A→Z.
States: Loading = 5 row skeletons · Empty = impossible (default roles always exist) · Error = pattern ·
Denied = pattern (no counts). Search with no hit: `roles.search.none`.
Mobile 390: one card per role; bars collapse to "7 وحدات مفعّلة من 15" + [التفاصيل]; the two top buttons go to an
overflow menu «⋯» except [+ دور جديد] which stays as a full-width button above the list.

## 2. Role page — `/admin/roles/:role_code`
Header: role name (ar · en), type chip, «{n} مستخدمين» link to tab 2, buttons: [حفظ التغييرات] (sticky, only when
dirty) · ⋮ menu: «نسخ الدور» (→ §3 prefilled) · «إعادة الصلاحيات الافتراضية» (default roles only) · «تعديل الاسم والوصف»
· «حذف الدور» (custom only). Tabs: «الصلاحيات» · «المستخدمون» · «السجل».

### 2.1 Tab «الصلاحيات» (the permission tree)
```
 ⟨ 🔍 ابحث في الصلاحيات ⟩   عرض ▾ (الكل / الممنوحة / غير الممنوحة / الجديدة)   [ توسيع الكل ] [ طي الكل ]
 ▾ الموظفون والهيكل التنظيمي                                   2 من 2  [ منح الكل ▾ ] [ إزالة الكل ]
   [x] عرض ملفات الموظفين والهيكل                     المدى: ( حسب التعيين ▾ )
   [x] إضافة الموظفين وتعديل بياناتهم  ⚠                 المدى: ( حسب التعيين ▾ )
 ▾ الحضور والدوام                                              3 من 9
   [x] عرض الحضور والدوامات والتصحيحات                  المدى: ( فريقه ▾ )
   [ ] تسجيل البصمات يدوياً واستيراد ملفات البصمة          المدى: —
   [x] نشر جدول الدوامات  ⚠                                المدى: ( حسب التعيين ▾ )
   …
 ▸ إعدادات الشركة                                              0 من 4   (على مستوى الشركة — بلا مدى)
```
| Control | Choices / default | Does | Who | Affects elsewhere |
|---------|-------------------|------|-----|-------------------|
| Module group (disclosure) | collapsed by default except modules with ≥1 grant | shows rows; header shows "{granted} من {total}" | read | — |
| [منح الكل ▾] per module | «منح الكل بمدى: نفسه فقط / فريقه / حسب التعيين» | ticks every row in the module with that reach | manage | — |
| [إزالة الكل] per module | — | unticks every row | manage | — |
| Checkbox per permission | on/off | grant/remove (draft until save) | manage | everyone holding the role, from the save on |
| المدى ▾ per granted permission | نفسه فقط / فريقه / حسب التعيين (default for a new grant: **حسب التعيين**) **[D1]**; flat permissions show «على مستوى الشركة» text, no select | sets the grant's reach | manage | which people's data the holder reaches |
| ⚠ marker | on sensitive permissions (list in §8.2) | tooltip-free: the label itself is followed by visually-hidden "صلاحية حساسة"; a short note under the row when ticked: `roles.sensitive.note` | — | — |
| Row "ⓘ" | — | opens a small panel: plain-language description, which screens it opens, which other permission it needs (e.g. reports.payroll needs payroll.run.read) | read | — |
| Search / عرض ▾ | as drawn; «الجديدة» = codes added after the role's last review | filter | read | — |
| [حفظ التغييرات] | — | opens the **save review** dialog (below) | manage | — |

Save review dialog (always, because a role change hits many people at once):
```
┌ مراجعة التغييرات على «مشرف الفرع» ─────────────────────────────┐
│ سيتأثر 6 مستخدمين بهذا التغيير.                                │
│ + منح: نشر جدول الدوامات (حسب التعيين) ⚠                        │
│ − إزالة: تصدير ملف التحويل البنكي                                 │
│ ~ تغيير المدى: عرض الحضور  من «حسب التعيين» إلى «فريقه»          │
│ ⟨ سبب التغيير (اختياري، يظهر في السجل) ⟩                         │
│                        [ إلغاء ]  [ حفظ وتطبيق على 6 مستخدمين ] │
└────────────────────────────────────────────────────────────────┘
```
Rules shown in the UI (server enforces them; the UI only explains):
- A user cannot grant a permission, or a reach, he does not hold himself → the row's checkbox stays enabled but on
  save the server answers 403 per code; the dialog lists them: `roles.error.not_held`. **[D2]**
- `owner` role: tree is read-only («يملك مالك الحساب كل الصلاحيات دائماً»).
- A user editing a role he holds himself may only remove, not add (no self-escalation) → `roles.error.self_add`. **[D2]**
- Concurrent edit: save sends `expected_version`; 409 → `roles.error.stale` + [تحديث الصفحة] (draft lost; dialog
  says so before reload).
- Unsaved-changes guard on leaving the page (same pattern as 02 §4).

### 2.2 Tab «المستخدمون»
Table: الاسم · الكيان/الوحدة · مدى التعيين · منذ · ⋮ («تغيير المدى» → §5 prefilled · «إزالة الدور» → confirm).
[+ تعيين مستخدم] → §5 with this role fixed. Remove confirm: `roles.unassign.confirm`; last active owner → 409
LAST_OWNER → `users.last_owner_blocked` (02). Empty: `roles.users.empty`. Mobile: cards, ⋮ stays at inline-end.

### 2.3 Tab «السجل»
Audit events of this role and its assignments, newest first: when · who · what (granted/removed/reach changed/
renamed/assigned/unassigned/restored defaults) · reason · [التفاصيل] (before/after list). Filter: date range, kind.
Source: `GET /v1/audit/events?entity_type=role&entity_id={role_id}` (+ `entity_type=role_assignment`). Needs
`platform.audit.read`; without it the tab is hidden (not denied — the rest of the page is still useful).

### 2.4 Danger actions (each a dialog naming the action, never "موافق")
| Action | Shown when | Dialog | Server rule |
|--------|-----------|--------|-------------|
| حذف الدور | custom role | 0 users: `roles.delete.confirm` · ≥1 user: `roles.delete.in_use` (no delete button; link to tab 2) | 409 ROLE_IN_USE |
| إعادة الصلاحيات الافتراضية | default role except owner, badge «معدَّل» | shows the diff (as save review) then [إعادة الافتراضي] | audited `access.role.restore_defaults` |
| Granting a ⚠ permission at «حسب التعيين» to a role whose users include an assignment of «كل الشركة» | on save | extra line in the review dialog `roles.sensitive.wide` | — |

### 2.5 Compare two roles — `/admin/roles/compare?a=…&b=…`
Two role pickers, then one table: الصلاحية · الدور أ · الدور ب, showing only rows that differ (toggle «عرض المتطابق
أيضاً»). Cells: "—" / reach name. Read only. Mobile: one column per role stacked under each permission label.

## 3. New role dialog
```
┌ دور جديد ──────────────────────────────────────────────┐
│ ⟨ اسم الدور بالعربية * ⟩      ⟨ اسم الدور بالإنجليزية * ⟩ │
│ ⟨ وصف قصير (اختياري) ⟩                                  │
│ البداية:  (•) دور فارغ   ( ) نسخة من دور ▾ [ اختر ]        │
│ ( ) قالب جاهز ▾  [ اطلاع فقط على كل شيء · مشرف فرع · مسؤول حضور · مسؤول رواتب ] │
│                                     [ إلغاء ] [ إنشاء ومتابعة ] │
└────────────────────────────────────────────────────────┘
```
| Control | Rules | Default |
|---------|-------|---------|
| Name ar / en | 1–100 chars, unique per company (case-insensitive) → `roles.name.taken` | empty |
| Description | 0–300 chars | empty |
| Start from | blank / copy of a role / a starter template (§8.3) | blank |
After create → §2 of the new role with the tree open. The role code is generated by the server (`c_` + 8 chars);
users never type or see it except in the ⓘ panel (LTR). **[D3]**

## 4. User access page — `/admin/users/:membership_id/access`
```
┌ المستخدمون › خالد — اسم تجريبي › الصلاحيات ─────────────────── [ + إضافة دور ] ┐
│ الأدوار                                                                       │
│  مدير مباشر          المدى: فريقه                 منذ 01 نوفمبر 2026   ⋮      │
│  مسؤول حضور (مخصّص)  المدى: كيان نظامي — فرع جدة    منذ 05 ديسمبر 2026   ⋮      │
│ ─────────────────────────────────────────────────────────────────────────── │
│ ما يستطيع فعله فعلياً   ⟨ 🔍 ⟩  الوحدة ▾                                      │
│ ▾ الحضور والدوام                                                             │
│   عرض الحضور والدوامات       فريقه + موظفو فرع جدة   ⓘ لماذا؟                   │
│   نشر جدول الدوامات ⚠         موظفو فرع جدة            ⓘ لماذا؟                   │
└──────────────────────────────────────────────────────────────────────────────┘
```
- «لماذا؟» opens: "من دور «مسؤول حضور»: الصلاحية بمدى «حسب التعيين» × تعيين «كيان نظامي — فرع جدة»". One line per
  contributing role (union is visible).
- Reach text is computed by the server (`effective-permissions`), never by the UI, so UI and API never disagree.
- Row ⋮ on a role: «تغيير المدى» (→ §5) · «إزالة الدور» (confirm `roles.unassign.confirm`).
- Self-view: any user may open «صلاحياتي» from My account (read-only same page, no ⋮) — helps "why can't I see X".
  Needs no permission (own data). **[D4]**
States: Loading skeleton · Error pattern · Denied (needs `platform.user.read` + `platform.role.read`) · user without
roles: `roles.access.none`.
Mobile 390: roles as cards; effective list grouped by module, reach text on its own line under the label.

## 5. Assign / change role dialog
| Control | Choices | Default | Rule |
|---------|---------|---------|------|
| الدور ▾ | roles the caller may assign (server list) | — (fixed when opened from a role) | caller must hold every grant of the role at a covering reach (existing 403) |
| مدى التعيين ( ) | كل الشركة · كيان نظامي ▾ · وحدة تنظيمية ▾ (يشمل الوحدات التابعة) · فريقه · نفسه فقط | the role's usual reach (owner/hr_* → كل الشركة, manager → فريقه, employee → نفسه فقط, custom → نفسه فقط) | owner only with كل الشركة (existing 400 OWNER_REQUIRES_ALL) |
| Preview line | "سيستطيع: عرض الحضور لـ 37 موظفاً، نشر جدول الدوامات لـ 37 موظفاً…" (top 5 + «والمزيد») | — | from a dry-run endpoint |
| [تعيين] / [حفظ المدى] | — | — | audited + security alert (existing) |
Change of reach is ONE call (atomic), not remove + add. Errors: ALREADY_ASSIGNED → `roles.assign.already`;
UNKNOWN legal entity / org unit → inline.

## 6. "Who can…?" — `/admin/roles/lookup`
Pick a permission (searchable by Arabic label) → list of users who hold it: الاسم · عبر الدور · المدى الفعلي ·
[صلاحيات المستخدم ›]. Optional "بخصوص موظف ▾": narrows to users whose reach covers that employee (answers "who can see
Nora's salary?"). Export CSV (`platform.role.read` + `platform.user.read`; audited `access.lookup.export`). Empty:
`roles.lookup.none`. This is a read-only page; it shows no salary or personal data, only names and roles.

## 7. Change log entry points
- Role page tab «السجل» (§2.3) · user access page «سجل التغييرات» link → audit log filtered to that membership ·
  audit log (02 §5) gets action labels for `access.role.*` (§8.4 keys).

---

## 8. Data, API and permissions (what backend builds)

### 8.1 What exists today (main @ 64f1e99)
| Thing | Status |
|-------|--------|
| Tables `roles` (code, name_ar/en, is_system), `role_permissions` (role_id, permission_code), `membership_roles` (role_code, role_id, scope ALL/LEGAL_ENTITY/ORG_UNIT/TEAM/SELF + refs) | exist (0009) |
| `GET /v1/access/permissions`, `GET /v1/access/roles`, `GET /v1/access/users`, `POST /v1/access/users/{id}/roles`, `DELETE …/roles/{role_code}` | exist |
| Permissions `platform.role.read`, `platform.role.assign`, `platform.user.read`, `platform.audit.read` | exist (0029) |
| ORG_UNIT assignment reach | refused today (400 `scope` NOT_AVAILABLE) although `org_units` now exist (0015) |
| Create/edit/delete role, edit grants, reach per grant, effective permissions, lookup, atomic reach change | **missing** |

### 8.2 Missing — exact changes
DB (claude-db, one migration):
- `role_permissions.reach text NOT NULL DEFAULT 'ASSIGNED' CHECK (reach IN ('SELF','TEAM','ASSIGNED'))` — expand-only;
  existing grants keep today's behaviour (ASSIGNED). Grant changes stay DELETE + INSERT; add `UPDATE (reach)` grant.
- `roles.description_ar`, `roles.description_en` (text ≤ 300, nullable), `roles.version integer NOT NULL DEFAULT 1`,
  `roles.customized boolean NOT NULL DEFAULT false` (default role changed by the company), `roles.reviewed_catalog_at
  timestamptz` (for the «الجديدة» filter), `roles.created_by_membership_id uuid` (FK user_memberships).
- `membership_roles.scope_org_unit_id` FK → `org_units (tenant_id, id)`; ORG_UNIT reach covers sub-units.
- Permission catalog: `is_scoped boolean` and `is_sensitive boolean` on `permissions` (global, written by migration) —
  or the same two flags on `PermissionDef` in the registry served by `GET /v1/access/permissions`. **[A1]** registry
  is enough (UI reads them from the API); claude-backend chooses.

API (contract first):
| Endpoint | Body / result | Rules |
|----------|---------------|-------|
| `GET /v1/access/permissions` (extend) | each item + `module`, `scoped`, `sensitive`, `requires: [code]`, `added_at` | read |
| `GET /v1/access/roles/{role_code}` | role + `grants: [{code, reach}]` + `version` + `user_count` + `customized` | read |
| `POST /v1/access/roles` | `{name_ar, name_en, description_ar?, description_en?, copy_from_role_code?, template?}` → 201 role | `platform.role.manage`; 400 `name_ar` TAKEN |
| `PATCH /v1/access/roles/{role_code}` | names/descriptions | manage; system role names read-only (400 SYSTEM_ROLE) |
| `PUT /v1/access/roles/{role_code}/grants` | `{grants:[{code, reach}], expected_version, reason?}` → 200 `{role, added, removed, reach_changed}` | manage; 403 per code `NOT_HELD` (caller lacks code or reach); 403 `SELF_ESCALATION` (adds to a role the caller holds); 409 `STALE_VERSION`; 400 `owner` READ_ONLY; 400 `reach` NOT_SCOPED for a flat code; audited `access.role.grants_update` with before/after + security alert when a sensitive code is added |
| `POST /v1/access/roles/{role_code}/restore-defaults` | `{expected_version}` | manage; default roles except owner |
| `DELETE /v1/access/roles/{role_code}` | — → 204 | manage; custom only; 409 ROLE_IN_USE |
| `PUT /v1/access/users/{membership_id}/roles/{role_code}` | `{scope, legal_entity_id?, org_unit_id?}` | `platform.role.assign`; atomic reach change; audited |
| `POST /v1/access/users/{membership_id}/roles/preview` | same as assign → `{counts: [{code, people}]}` dry run, writes nothing | assign |
| `GET /v1/access/users/{membership_id}/effective-permissions` | `[{code, reach_text_key, people_count?, via: [{role_code, grant_reach, assignment_scope, legal_entity_id?, org_unit_id?}]}]` | `platform.user.read` + `platform.role.read`, or own membership |
| `GET /v1/access/permissions/{code}/holders?employee_id=` | page of `{membership_id, via:[…]}` | read + user.read |
| `GET /v1/access/permissions/{code}/holders/export` | CSV | same; audited |
Enforcement change (access crate): the people set of a check = set(grant reach) ∩ set(assignment scope), union over
roles. Role×action matrix test (QUALITY C) extended with reach cases; isolation test for the new columns.

New permission code: **`platform.role.manage`** — "Create, edit and delete roles and their grants" — default: owner
only (implicit), sensitive. **[D2]**

### 8.3 Permission labels (Arabic UI) and grouping — for every code that exists today
Module groups (tree order): الموظفون والهيكل · الحضور والدوام · الإجازات · الرواتب · السلف · نهاية الخدمة · العهد ·
المخالفات والجزاءات · الخطابات · الطلبات والموافقات · التقارير · لوحة اليوم والتنبيهات · الخدمة الذاتية · إعدادات
الشركة والأمان. «نطاق» = scoped (has a reach); ⚠ = sensitive.

| Code | Arabic label | Scoped | ⚠ |
|------|--------------|--------|---|
| people.employee.read | عرض ملفات الموظفين والهيكل التنظيمي | نعم | |
| people.employee.write | إضافة الموظفين وتعديل ملفاتهم وعقودهم ووثائقهم | نعم | ⚠ |
| time.attendance.read | عرض الدوامات والبصمات والحضور والتصحيحات | نعم | |
| time.punch.manage | تسجيل البصمات يدوياً واستيراد ملفات البصمة | نعم | |
| time.shift.manage | إدارة الدوامات وتعيينها | نعم | |
| time.correction.submit | طلب تصحيح حضور لنفسه | لا (ذاتي) | |
| time.correction.submit_on_behalf | طلب تصحيح حضور نيابةً عن موظف | نعم | |
| leave.request.read | عرض الإجازات والأرصدة والعطل | نعم | |
| leave.request.submit | طلب إجازة لنفسه | لا (ذاتي) | |
| leave.request.submit_on_behalf | طلب إجازة نيابةً عن موظف | نعم | |
| leave.type.manage | إدارة أنواع الإجازات والعطل الرسمية وتعديل الأرصدة | لا | ⚠ |
| payroll.run.read | عرض مسيرات الرواتب وكشوفها ومكوّنات الأجر | نعم | ⚠ |
| payroll.run.manage | إعداد مسير الرواتب واحتسابه وتعديل بنوده | نعم | ⚠ |
| payroll.run.lock | اعتماد مسير الرواتب نهائياً (قفل) | لا | ⚠ |
| payroll.run.export | تصدير ملف التحويل البنكي | لا | ⚠ |
| payroll.component.manage | إدارة مكوّنات الأجر الثابتة ونسب التأمينات | نعم | ⚠ |
| payroll.payslip.read_own | عرض وتنزيل كشف راتبه | لا (ذاتي) | |
| loans.loan.read | عرض السلف | نعم | |
| loans.loan.request | طلب سلفة لنفسه | لا (ذاتي) | |
| loans.loan.request_on_behalf | طلب سلفة نيابةً عن موظف | نعم | |
| loans.loan.manage | تسوية السلف مبكراً | نعم | ⚠ |
| eos.settlement.read | عرض مستحقات نهاية الخدمة وقواعدها | نعم | ⚠ |
| eos.settlement.manage | احتساب مستحقات نهاية الخدمة وإرسالها للاعتماد | نعم | ⚠ |
| eos.rule.manage | إدارة قواعد نهاية الخدمة | لا | ⚠ |
| custody.asset.read | عرض سجل العهد | لا | |
| custody.asset.manage | إضافة العهد وتعديلها وإخراجها من الخدمة | لا | |
| custody.assignment.read | عرض عهد الموظفين وإخلاء الطرف | نعم | |
| custody.assignment.manage | تسليم العهد واستلامها | نعم | |
| discipline.violation.read | عرض جدول المخالفات ومخالفات الموظفين | نعم | |
| discipline.violation.record | تسجيل المخالفات وإرسال الجزاء للاعتماد | نعم | ⚠ |
| discipline.rule.manage | إدارة جدول المخالفات والجزاءات | لا | ⚠ |
| letters.letter.read | عرض الخطابات وتنزيل الصادرة | نعم | |
| letters.letter.request | طلب خطاب لنفسه | لا (ذاتي) | |
| letters.letter.request_on_behalf | طلب خطاب نيابةً عن موظف | نعم | |
| letters.letter.revoke | إلغاء خطاب صادر | نعم | |
| letters.template.read | عرض قوالب الخطابات | لا | |
| letters.template.manage | تعديل قوالب الخطابات | لا | |
| approvals.type.read | استخدام الطلبات: الأنواع وطلباته وصندوق الموافقات والتفويض | لا | |
| approvals.type.manage | إدارة أنواع الطلبات ومسارات الموافقة | لا | ⚠ |
| approvals.request.submit | تقديم طلب لنفسه | لا (ذاتي) | |
| approvals.request.submit_on_behalf | تقديم طلب نيابةً عن شخص | نعم | |
| approvals.request.read | عرض الطلبات وسجلها | نعم | |
| approvals.request.cancel_any | إلغاء طلب شخص آخر | نعم | |
| approvals.delegation.manage_own | تفويض موافقاته لغيره | لا (ذاتي) | |
| approvals.delegation.manage | إدارة التفويضات لأي مستخدم | لا | ⚠ |
| reports.headcount.read | تقرير أعداد الموظفين | نعم | |
| reports.attendance.read | تقرير الحضور | نعم | |
| reports.leave.read | تقرير الإجازات والأرصدة | نعم | |
| reports.payroll.read | تقرير مسير الرواتب (يتطلب عرض المسيرات) | نعم | ⚠ |
| reports.documents.read | تقرير الوثائق والعقود المنتهية | نعم | |
| reports.eos.read | تقرير التزامات نهاية الخدمة (يتطلب عرض المستحقات) | نعم | ⚠ |
| reports.loans.read | تقرير السلف القائمة (يتطلب عرض السلف) | نعم | |
| reports.discipline.read | تقرير المخالفات (يتطلب عرض المخالفات) | نعم | |
| today.board.read | لوحة اليوم وتنبيهاتها | نعم | |
| alerts.hr_alert.receive | استلام تنبيهات الموارد البشرية | نعم | |
| alerts.notification.read_own | قراءة إشعاراته | لا (ذاتي) | |
| selfservice.summary.read | الصفحة الرئيسية للموظف | لا (ذاتي) | |
| platform.company.read | عرض ملف الشركة والكيانات النظامية | لا | |
| platform.company.update | تعديل ملف الشركة والكيانات النظامية | لا | ⚠ |
| platform.settings.read | عرض إعدادات الشركة | لا | |
| platform.settings.update | تعديل إعدادات الشركة | لا | ⚠ |
| platform.role.read | عرض الأدوار والصلاحيات | لا | |
| platform.role.assign | تعيين الأدوار للمستخدمين | لا | ⚠ |
| platform.role.manage (new) | إنشاء الأدوار وتعديل صلاحياتها وحذفها | لا | ⚠ |
| platform.user.read | عرض المستخدمين وأدوارهم | لا | |
| platform.audit.read | عرض سجل التدقيق | لا | ⚠ |
"لا (ذاتي)" = always about the holder himself; the reach select is hidden and the row says «لنفسه فقط».
New codes from cards T-0143/T-0144/T-0146/T-0147 (specs 07–10) join this table in their own module groups; each
spec lists its labels. A permission code without an Arabic label fails a web test (claude-web adds the test).

Starter templates (§3), as data in the access crate, editable after creation:
| Template | Grants |
|----------|--------|
| اطلاع فقط على كل شيء | every `*.read` code + `reports.*` at ASSIGNED; no write, no export of bank file |
| مشرف فرع | people.employee.read, time.attendance.read, leave.request.read, discipline.violation.read, approvals.request.read at ASSIGNED; time.punch.manage at ASSIGNED |
| مسؤول حضور | time.* except shift templates manage + reports.attendance.read at ASSIGNED |
| مسؤول رواتب | payroll.run.read, payroll.run.manage, payroll.component.manage, reports.payroll.read at ASSIGNED (no lock, no export: maker only) |

### 8.4 Copy (Arabic first)
| Key | Arabic | English |
|-----|--------|---------|
| roles.title | الأدوار والصلاحيات | Roles and permissions |
| roles.new | دور جديد | New role |
| roles.lookup | من يملك صلاحية…؟ | Who has a permission? |
| roles.compare | مقارنة دورين | Compare two roles |
| roles.type.system / custom | أساسي / مخصّص | Built-in / Custom |
| roles.customized | معدَّل | Changed |
| roles.users_count | {n, plural, zero {لا مستخدمين} one {مستخدم واحد} two {مستخدمان} few {# مستخدمين} many {# مستخدماً} other {# مستخدم}} | {n, plural, =0 {No users} one {# user} other {# users}} |
| roles.module_coverage | {module}: {granted} من {total} | {module}: {granted} of {total} |
| roles.new_codes_banner | {n, plural, one {أضيفت صلاحية جديدة للنظام ولم تُراجَع في الأدوار المعدَّلة.} two {أضيفت صلاحيتان جديدتان للنظام ولم تُراجَعا في الأدوار المعدَّلة.} few {أضيفت # صلاحيات جديدة للنظام ولم تُراجَع في الأدوار المعدَّلة.} many {أضيفت # صلاحية جديدة للنظام ولم تُراجَع في الأدوار المعدَّلة.} other {أضيفت # صلاحية جديدة للنظام ولم تُراجَع في الأدوار المعدَّلة.}} | {n, plural, one {A new permission was added and is not reviewed in changed roles.} other {# new permissions were added and are not reviewed in changed roles.}} |
| roles.search.none | لا يوجد دور أو صلاحية بهذا الاسم. | No role or permission matches. |
| roles.tab.permissions / users / log | الصلاحيات / المستخدمون / السجل | Permissions / Users / History |
| roles.reach | المدى | Reach |
| roles.reach.self / team / assigned | نفسه فقط / فريقه / حسب التعيين | Self only / Own team / As assigned |
| roles.reach.flat | على مستوى الشركة | Company-wide |
| roles.reach.own_only | لنفسه فقط | For oneself only |
| roles.reach.help | «حسب التعيين» يعني أن المدى يحدده تعيين الدور لكل مستخدم (كل الشركة، كيان، وحدة…). | "As assigned" means the reach comes from how the role is given to each user (whole company, an entity, a unit…). |
| roles.grant_all | منح الكل بمدى: {reach} | Grant all with reach: {reach} |
| roles.remove_all | إزالة الكل | Remove all |
| roles.sensitive | صلاحية حساسة | Sensitive permission |
| roles.sensitive.note | تتيح هذه الصلاحية الوصول لبيانات مالية أو تغيير إعدادات تمس الجميع. امنحها لمن يحتاجها فقط. | This permission reaches pay data or changes settings that affect everyone. Grant it only where needed. |
| roles.sensitive.wide | بعض مستخدمي هذا الدور معيّنون على كل الشركة، فستشملهم الصلاحية الحساسة لكل الموظفين. | Some users of this role are assigned to the whole company, so the sensitive permission will cover every employee. |
| roles.review.title | مراجعة التغييرات على «{role}» | Review changes to "{role}" |
| roles.review.affected | {n, plural, zero {لا يوجد مستخدمون لهذا الدور حالياً.} one {سيتأثر مستخدم واحد بهذا التغيير.} two {سيتأثر مستخدمان بهذا التغيير.} few {سيتأثر # مستخدمين بهذا التغيير.} many {سيتأثر # مستخدماً بهذا التغيير.} other {سيتأثر # مستخدم بهذا التغيير.}} | {n, plural, =0 {No users have this role now.} one {# user will be affected.} other {# users will be affected.}} |
| roles.review.add / remove / reach | منح: {perm} ({reach}) / إزالة: {perm} / تغيير المدى: {perm} من «{from}» إلى «{to}» | Grant: {perm} ({reach}) / Remove: {perm} / Reach: {perm} from "{from}" to "{to}" |
| roles.review.reason | سبب التغيير (اختياري، يظهر في السجل) | Reason (optional, shown in history) |
| roles.review.save | {n, plural, zero {حفظ} one {حفظ وتطبيق على مستخدم واحد} two {حفظ وتطبيق على مستخدمَين} few {حفظ وتطبيق على # مستخدمين} many {حفظ وتطبيق على # مستخدماً} other {حفظ وتطبيق على # مستخدم}} | {n, plural, =0 {Save} one {Save and apply to # user} other {Save and apply to # users}} |
| roles.error.not_held | لا يمكنك منح صلاحية أو مدى لا تملكه أنت: {list} | You can't grant a permission or reach you don't hold: {list} |
| roles.error.self_add | لا يمكن إضافة صلاحيات إلى دور تحمله أنت. اطلب ذلك من مالك الحساب. | You can't add permissions to a role you hold. Ask the account owner. |
| roles.error.stale | عدّل شخص آخر هذا الدور قبل قليل. حدّث الصفحة لترى آخر نسخة؛ تعديلاتك الحالية لن تُحفظ. | Someone else changed this role just now. Refresh to see the latest version; your current edits won't be saved. |
| roles.owner_readonly | يملك مالك الحساب كل الصلاحيات دائماً، ولا يمكن تعديلها. | The account owner always has every permission; it can't be changed. |
| roles.copy | نسخ الدور | Duplicate role |
| roles.restore | إعادة الصلاحيات الافتراضية | Restore default permissions |
| roles.restore.confirm | ستعود صلاحيات «{role}» كما كانت عند إنشاء الشركة. هذه هي الفروقات: | "{role}" will go back to its original permissions. These are the differences: |
| roles.delete | حذف الدور | Delete role |
| roles.delete.confirm | سيُحذف الدور «{role}» نهائياً. لا يوجد مستخدمون عليه. | The role "{role}" will be deleted for good. No users have it. |
| roles.delete.in_use | لا يمكن حذف الدور لأنه معيّن لـ {count}. أزله منهم أولاً. | This role can't be deleted while {count} have it. Remove it from them first. |
| roles.name.ar / en / desc | اسم الدور بالعربية / اسم الدور بالإنجليزية / وصف قصير | Role name in Arabic / Role name in English / Short description |
| roles.name.taken | يوجد دور بهذا الاسم. اختر اسماً آخر. | A role with this name exists. Choose another name. |
| roles.start.blank / copy / template | دور فارغ / نسخة من دور / قالب جاهز | Empty role / Copy of a role / Starter template |
| roles.create | إنشاء ومتابعة | Create and continue |
| roles.users.empty | لا يوجد مستخدمون على هذا الدور. | No users have this role. |
| roles.assign | تعيين مستخدم | Assign a user |
| roles.assign.reach | مدى التعيين | Assignment reach |
| roles.assign.scope.all / entity / unit / team / self | كل الشركة / كيان نظامي / وحدة تنظيمية (مع الوحدات التابعة) / فريقه / نفسه فقط | Whole company / Legal entity / Org unit (with sub-units) / Own team / Self only |
| roles.assign.preview | سيستطيع: {list} | Will be able to: {list} |
| roles.assign.already | هذا الدور معيّن لهذا المستخدم. غيّر المدى بدلاً من تعيينه مرة أخرى. | The user already has this role. Change its reach instead. |
| roles.unassign.confirm | ستُزال صلاحيات دور «{role}» من {user} فوراً. | {user} will lose the permissions of "{role}" right away. |
| roles.access.title | الصلاحيات | Permissions |
| roles.access.effective | ما يستطيع فعله فعلياً | What this user can actually do |
| roles.access.why | لماذا؟ | Why? |
| roles.access.via | من دور «{role}»: مدى الصلاحية «{grant}» × تعيين «{assignment}» | From "{role}": permission reach "{grant}" × assignment "{assignment}" |
| roles.access.none | لا توجد أدوار لهذا المستخدم، فلا يرى إلا ما يخصه. | This user has no roles, so only sees their own things. |
| roles.lookup.pick | اختر صلاحية | Choose a permission |
| roles.lookup.about | بخصوص موظف (اختياري) | About an employee (optional) |
| roles.lookup.none | لا يملك أحد هذه الصلاحية حالياً. | Nobody has this permission now. |
| roles.log.empty | لا توجد تغييرات مسجّلة على هذا الدور. | No recorded changes to this role. |
| audit.action.access.role.create / grants_update / restore_defaults / delete / rename | إنشاء دور / تعديل صلاحيات دور / إعادة صلاحيات افتراضية / حذف دور / تعديل اسم دور | Role created / Role permissions changed / Defaults restored / Role deleted / Role renamed |

### 8.5 RTL, accessibility, mobile
- Tree = `role="tree"` is NOT used (complex keyboard model); use disclosure buttons + a plain list of checkboxes;
  each reach select's accessible name = "المدى: {permission label}".
- Coverage bars are decorative (`aria-hidden`), the "{granted} من {total}" text is the real content.
- Sticky save bar never hides a focused control (2.4.11): page bottom padding = bar height.
- 390 px: module header wraps (count on its own line); checkbox + label on one row (44 px target), reach select
  full-width below; save review dialog becomes a bottom sheet; compare = stacked.

## 9. Decisions for claude-orch to check
| # | Decision | Why |
|---|----------|-----|
| D1 | Reach lives **on each grant** (SELF / TEAM / ASSIGNED) and the assignment keeps its own reach; effective = overlap. Default for every existing and new grant: ASSIGNED | Gives per-permission self/team/all like the parity target without breaking the 0009 assignment scope; expand-only migration |
| D2 | New `platform.role.manage`, owner only by default; nobody grants what he lacks; no adding to a role you hold | Stops privilege escalation through role editing (the assign rule already does this for assignments) |
| D3 | Role codes are server-generated for custom roles | Users should not invent codes; codes are LTR noise in an Arabic screen |
| D4 | Every user can see his own effective permissions (read-only) | Answers "why can't I see X" without calling HR; reveals nothing beyond his own rights |
| D5 | Default roles (except owner) are editable, with «معدَّل» badge and «إعادة الافتراضي» | Real companies tune the manager/employee roles; a way back avoids lock-in to mistakes |
| D6 | New permission codes from a release: auto-granted to unchanged default roles (registry), only *flagged* on changed/custom roles | Never silently widen a role the company tuned |
| D7 | Pay-group reach for payroll permissions is NOT in this card (no pay groups yet — wave 2 T-0150); legal-entity reach covers multi-entity payroll today | Avoid a model for data that does not exist |

## 10. Acceptance checks (build is done when all pass)
1. Owner creates «مدقق» from template «اطلاع فقط»: it has every read code, no write code; assigning it to a user
   at «كل الشركة» shows read-only screens and no create/edit buttons anywhere.
2. Grant `time.attendance.read` with reach «فريقه» on a role assigned at «كيان نظامي: جدة»: the user sees only his
   own reports who are in Jedda (DB test + E2E).
3. HR admin without `platform.role.manage` sees no «دور جديد», no checkboxes enabled, deep link to save → 403.
4. A user who lacks `payroll.run.lock` cannot add it to any role (403 NOT_HELD listed in the dialog).
5. A user cannot add permissions to a role he holds (403 SELF_ESCALATION); removing is allowed.
6. Two admins edit the same role: second save gets 409 STALE_VERSION and the stale copy.
7. Delete a custom role with users → blocked with the count; with none → deleted, audited.
8. Effective permissions of a user with two roles show the union and «لماذا؟» names both roles.
9. «من يملك صلاحية…» for `payroll.run.lock` lists exactly the holders; with «بخصوص موظف» it drops users whose reach
   does not cover him.
10. Every change appears in the role's «السجل» with before/after; sensitive additions raise a security alert.
11. Every permission code returned by the API has an Arabic label (web test), and every screen works at 390 px and
    320 px reflow, keyboard only, in Arabic and English.
12. Role × action matrix test extended with reach SELF/TEAM/ASSIGNED; isolation test covers the new columns.
