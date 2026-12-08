# 05 — Requests & approvals

> Card T-0039 · Source: specs/approvals-engine.md §2–§10 · Conventions + status/decision terms: README.md §5
> Permissions (spec §2): configure types/chains = OWNER, HR_ADMIN · submit = per request type (self or on behalf) ·
> approve = the step's actor · view = requester, actors, HR scope.
> Mirrored requests from the source HR system (spec §6, §8) appear read-only with a source tag; acting on them goes
> through the confirmed-action flow (preview + human confirm — CONSTRAINTS rule 26). Request types themselves
> (leave, loan, letter…) come from Phase 4 modules; here they are generic.

Nav: «الطلبات» (my requests) · «الموافقات» (inbox, with a count badge) · Company admin › «أنواع الطلبات».

---

## 1. Request types — list `/admin/request-types`
```
┌ إدارة الشركة › أنواع الطلبات ───────────────────────────────────────────────┐
│ ⟨ 🔍 بحث ⟩   الوحدة ▾   الحالة ▾                                           │
│ النوع                 الوحدة       مسارات الموافقة   مقدّم الطلب       مفعّل    │
│ طلب إجازة (تجريبي)    الإجازات     2                 الموظف نفسه      [■ ]  › │
│ طلب خطاب تعريف        الخطابات     1                 الموظف / نيابةً   [■ ]  › │
│ طلب سلفة · من {source} السلف       1 (للعرض فقط)     —                 —    › │
└──────────────────────────────────────────────────────────────────────────────┘
```
- Types are created by modules (not free-form in v1); this screen enables/disables them and edits form fields,
  chains and steps. Disabling a type with open requests → confirm: open requests continue, new ones blocked.
- Mirrored types: source chip `approvals.source.mirrored` ("من {source} · للعرض فقط"), toggle and edit hidden.
  `{source}` = the connector's display name from the connector registry (never hard-coded: connectors are
  pluggable — extensibility.md; a second source needs no new copy keys). `{product}` = `app.productName` from
  config (CONSTRAINTS rules 30–31). Both are inserted as nouns, so no agreement problem in Arabic.

| State | Behavior |
|-------|----------|
| Loading | Table skeleton |
| Empty | `approvals.types.empty` (no module providing request types is enabled yet) |
| Error | Pattern |
| Denied | OWNER/HR_ADMIN only; others → Denied |

## 2. Request type editor — `/admin/request-types/:id`
Tabs: «النموذج» · «مسارات الموافقة» · «تجربة».
```
 Tab مسارات الموافقة:
┌ مسارات الموافقة (يُختار أعلى مسار مفعّل ينطبق شرطه) ─────────── [ إضافة مسار ] ┐
│ ≡ 1  مسار الإدارة التنفيذية   الشرط: الإدارة = التنفيذية      مفعّل  [تعديل] ⋮ │
│ ≡ 2  المسار العام             الشرط: (بدون شرط — يطبَّق على الكل) مفعّل [تعديل] ⋮ │
└──────────────────────────────────────────────────────────────────────────────┘
 Chain editor (drawer):
  ⟨ اسم المسار ⟩   الأولوية: 1   [■ مفعّل]
  الشرط:  [ الحقل ▾ ] [ يساوي ▾ ] [ القيمة ▾ ]   [+ شرط]  (و / أو ▾)
  الخطوات:
   1) المدير المباشر (المستوى 1)   المدة: يومان   عند التأخير: تصعيد ▾      [↑][↓][🗑]
   2) مدير الموارد البشرية (دور)   المدة: 3 أيام  عند التأخير: تحويل للمفوَّض ▾
   [+ إضافة خطوة]
  [ حفظ ] [ إلغاء ]
 Tab تجربة:
  اختر موظفاً تجريبياً ⟨▾⟩ + قيم الطلب → [ تجربة ]
  النتيجة: سيُطبَّق «مسار الإدارة التنفيذية» → 1) أحمد — اسم تجريبي (المدير المباشر) 2) …
           أو: لا يوجد مسار ينطبق → سيُرسل الطلب لمدير الموارد البشرية (spec §6 fallback)
```
- Priority = order in the list; reorder by drag **and** by ↑/↓ buttons (keyboard + 2.5.7 dragging alternative).
- Condition builder = field / operator / value rows joined by AND/OR (spec §6: no code eval). One level of grouping
  in v1 (all AND or all OR) — the UI shows the rule as a sentence under the builder ("ينطبق إذا كانت الإدارة =
  التنفيذية و نوع الإجازة = سنوية").
- Step actor types: PERSON (pick user) · ROLE (pick role) · RELATIVE (المدير المباشر مستوى 1 / مستوى 2 / رئيس القسم).
- On-timeout: ESCALATE / AUTO_SKIP / DELEGATE (README terms) + SLA days (integer ≥ 1).
- Saving a chain → confirm with a before/after summary (audited, spec §10). Changes apply to NEW requests only —
  say so (`approvals.chain.applies_new`).
- Form tab: list of form fields (label ar/en, type, required) from the module's schema; v1 allows label/required/
  order changes only (schema owned by the module). Unsaved-changes guard as Settings.

| Key | Arabic | English |
|-----|--------|---------|
| approvals.types.title | أنواع الطلبات | Request types |
| approvals.types.col.type / module / chains / submitter / enabled | النوع / الوحدة / مسارات الموافقة / مقدّم الطلب / مفعّل | Type / Module / Approval paths / Submitted by / Enabled |
| approvals.submitter.self / on_behalf | الموظف نفسه / نيابةً عن موظف | The employee / On an employee's behalf |
| approvals.types.disable_confirm | الطلبات المفتوحة من هذا النوع تكمل مسارها، لكن لا يمكن تقديم طلبات جديدة منه. | Open requests of this type continue, but nobody can submit a new one. |
| approvals.types.empty | لا توجد أنواع طلبات بعد. تظهر هنا عند تفعيل وحدات مثل الإجازات أو الخطابات. | No request types yet. They appear here when modules such as leave or letters are turned on. |
| approvals.editor.tab.form / chains / test | النموذج / مسارات الموافقة / تجربة | Form / Approval paths / Test |
| approvals.chains.rule | يُختار أعلى مسار مفعّل ينطبق شرطه على الطلب. | The highest active path whose condition matches the request is used. |
| approvals.chain.add | إضافة مسار | Add approval path |
| approvals.chain.name | اسم المسار | Path name |
| approvals.chain.priority | الأولوية | Priority |
| approvals.chain.move_up / move_down | نقل لأعلى / نقل لأسفل | Move up / Move down |
| approvals.chain.condition | الشرط | Condition |
| approvals.chain.no_condition | بدون شرط (ينطبق على كل الطلبات) | No condition (applies to all requests) |
| approvals.chain.add_condition | إضافة شرط | Add condition |
| approvals.chain.join.and / or | و / أو | and / or |
| approvals.chain.op.eq / neq / gt / lt / in | يساوي / لا يساوي / أكبر من / أصغر من / ضمن | equals / does not equal / greater than / less than / is one of |
| approvals.chain.sentence | ينطبق إذا {conditions} | Applies when {conditions} |
| approvals.chain.steps | الخطوات | Steps |
| approvals.step.add | إضافة خطوة | Add step |
| approvals.step.actor | المعتمِد | Approver |
| approvals.step.actor.person / role / direct_manager_1 / direct_manager_2 / department_head | شخص محدد / دور / المدير المباشر / مدير المدير المباشر / رئيس القسم | A specific person / A role / Direct manager / Manager's manager / Department head |
| approvals.step.sla | المدة المحددة (أيام) | Time limit (days) |
| approvals.step.on_timeout | عند التأخير | If overdue |
| approvals.chain.applies_new | التعديل يطبَّق على الطلبات الجديدة فقط. الطلبات الحالية تكمل بمسارها القديم. | Changes apply to new requests only. Current requests keep their existing path. |
| approvals.chain.need_step | أضف خطوة واحدة على الأقل. | Add at least one step. |
| approvals.test.pick | اختر موظفاً لتجربة المسار | Choose an employee to test the path |
| approvals.test.run | تجربة | Run test |
| approvals.test.result | سيُطبَّق مسار «{chain}»: | The "{chain}" path will be used: |
| approvals.test.fallback | لا يوجد مسار ينطبق. سيذهب الطلب إلى مدير الموارد البشرية. | No path matches. The request will go to the HR admin. |
| approvals.test.missing_actor | لا يوجد {actor} لهذا الموظف، لذلك ستُصعَّد هذه الخطوة لمدير الموارد البشرية. | This employee has no {actor}, so this step will escalate to the HR admin. |

Editor states: Loading = tab skeleton · Error = pattern · Denied = as list · Empty chains = `approvals.chains.empty`
"لا توجد مسارات. بدون مسار، تذهب الطلبات لمدير الموارد البشرية." · Test with no employees yet = disabled with note.
RTL: step numbers and ↑/↓ semantics are logical (↑ = earlier step) — arrows are NOT mirrored (vertical); the drag
handle ≡ sits at inline-start. Condition rows read in RTL: الحقل ← العامل ← القيمة (start→end).
A11y: reorder announces "تم نقل {name} إلى الموضع {n}" politely; each step is a `<fieldset>` with legend
"الخطوة {n}"; delete step = icon button named "حذف الخطوة {n}".

## 3. My requests — `/requests`
```
┌ طلباتي ─────────────────────────────────────────────── [ طلب جديد ▾ ] ┐
│ تبويب: المفتوحة (2) | المنتهية | المسودات                             │
│ النوع          رقم الطلب   التاريخ        الحالة               الخطوة الحالية   │
│ طلب إجازة      R-000124    05 ديسمبر 2026   قيد الموافقة 1/2    بانتظار: المدير المباشر › │
│ طلب خطاب       R-000119    01 ديسمبر 2026   مُعاد للتعديل        [ تعديل وإعادة إرسال ] › │
└──────────────────────────────────────────────────────────────────────┘
```
- [طلب جديد ▾] lists enabled types the user may submit (+ "نيابةً عن موظف" for HR if allowed). The submission
  form itself belongs to each module (Phase 4); this card defines the frame: title, form, [إرسال الطلب], [حفظ كمسودة].
- RETURNED rows put the fix action in the row (design-system: action close to information).
- [إلغاء الطلب] on the detail while not final (SUBMITTED / IN_APPROVAL) — confirm dialog.

| State | Behavior |
|-------|----------|
| Loading | Table skeleton |
| Empty — open | `requests.empty_open` + [طلب جديد] |
| Empty — no types enabled | `requests.no_types` (no button) |
| Error | Pattern |
| Denied | N/A (own requests); [طلب جديد] hidden if no submittable type |

| Key | Arabic | English |
|-----|--------|---------|
| requests.title | طلباتي | My requests |
| requests.new | طلب جديد | New request |
| requests.on_behalf | نيابةً عن موظف | On behalf of an employee |
| requests.tab.open / closed / drafts | المفتوحة / المنتهية / المسودات | Open / Closed / Drafts |
| requests.col.type / number / date / status / current_step | النوع / رقم الطلب / التاريخ / الحالة / الخطوة الحالية | Type / Request no. / Date / Status / Current step |
| requests.step_progress | {current} من {total} | {current} of {total} |
| requests.waiting_for | بانتظار: {actor} | Waiting for: {actor} |
| requests.submit | إرسال الطلب | Submit request |
| requests.save_draft | حفظ كمسودة | Save as draft |
| requests.submitted | تم إرسال طلبك. ستصلك إشعارات عند كل قرار. | Your request was submitted. You'll be notified of each decision. |
| requests.resubmit | تعديل وإعادة إرسال | Edit and resubmit |
| requests.cancel | إلغاء الطلب | Cancel request |
| requests.cancel_confirm | إلغاء الطلب نهائي ولا يمكن التراجع عنه. يبقى الطلب وسجله محفوظين. | Cancelling is final and can't be undone. The request and its history are kept. |
| requests.empty_open | لا توجد طلبات مفتوحة. | You have no open requests. |
| requests.no_types | لا توجد أنواع طلبات متاحة لك حالياً. | No request types are available to you right now. |

## 4. Approvals inbox — `/approvals`
```
┌ الموافقات ──────────────────────────────────────────────────────────────────┐
│ تبويب: بانتظاري (5) | المتأخرة (1) | تم البت فيها | المفوَّضة إليّ                    │
│ ⟨ 🔍 بحث باسم الموظف أو رقم الطلب ⟩   النوع ▾   المصدر ▾   التاريخ ▾              │
│ [ ] الكل   (when bulk allowed)                    3 محددة: [ اعتماد المحدد ]      │
│ [ ] طلب إجازة · موظف (اسم تجريبي) · 3 أيام · منذ يومين · ⚠ تجاوز المدة   [اعتماد] [رفض] ⋯ › │
│ [ ] طلب سلفة · من {source} · للعرض فقط · …                     [ فتح للإجراء ] › │
└──────────────────────────────────────────────────────────────────────────────┘
```
- Row shows the key facts so most decisions need no click-through (the module provides a 1-line summary).
- No "undo" toast: an approval emits `request.approved` that other modules act on at once (spec §5), so a decision
  is final once confirmed. Row approve opens a small confirm popover with optional comment;
  [رفض] / [إعادة للتعديل] always require a comment.
- Bulk approve: only if the company setting allows it AND every selected request's type allows it (spec §7); bulk
  reject is NOT offered (each rejection needs its own reason). Mirrored requests can't be bulk-selected.
- Self-approval impossible (spec §6): the user's own requests never appear here; if reached by URL → detail page
  with `approvals.self_blocked`.
- Mirrored rows: [فتح للإجراء] → detail → confirmed-action flow (§5 below).

| State | Behavior |
|-------|----------|
| Loading | Row skeletons (6) |
| Empty — pending | `approvals.empty` (positive tone) |
| Empty — filter | `approvals.empty_filter` + [مسح الفلاتر] |
| Error | Pattern. Bulk partial failure → result dialog listing which succeeded / failed and why |
| Denied | Page visible to anyone who can be an actor; if the user is never an actor, nav item hidden and deep link → empty state (not an error — they simply have nothing) |

| Key | Arabic | English |
|-----|--------|---------|
| approvals.title | الموافقات | Approvals |
| approvals.tab.pending / overdue / decided / delegated | بانتظاري / المتأخرة / تم البت فيها / المفوَّضة إليّ | Waiting for me / Overdue / Decided / Delegated to me |
| approvals.search | بحث باسم الموظف أو رقم الطلب | Search by employee name or request no. |
| approvals.filter.type / source / date | النوع / المصدر / التاريخ | Type / Source / Date |
| approvals.source.native | {product} | {product} |
| approvals.source.mirrored | من {source} (للعرض فقط) | From {source} (view only) |
| approvals.overdue | تجاوز المدة المحددة | Past the time limit |
| approvals.select_all | تحديد الكل | Select all |
| approvals.selected | {count, plural, one {طلب واحد محدد} two {طلبان محددان} few {# طلبات محددة} many {# طلباً محدداً} other {# طلب محدد}} | {count, plural, one {# request selected} other {# requests selected}} |
| approvals.bulk_approve | اعتماد المحدد | Approve selected |
| approvals.bulk_confirm | سيتم اعتماد {count, plural, one {طلب واحد} two {طلبين} few {# طلبات} many {# طلباً} other {# طلب}}. لا يمكن التراجع عن الاعتماد. | {count, plural, one {# request} other {# requests}} will be approved. Approval can't be undone. |
| approvals.bulk_result | تم الاعتماد: {ok} · تعذّر الاعتماد: {failed}. راجع الأسباب أدناه. | Approved: {ok} · Couldn't approve: {failed}. See the reasons below. |
| approvals.approve | اعتماد | Approve |
| approvals.reject | رفض | Reject |
| approvals.return | إعادة للتعديل | Return for changes |
| approvals.delegate | تفويض | Delegate |
| approvals.comment | تعليق | Comment |
| approvals.comment_optional | تعليق (اختياري) | Comment (optional) |
| approvals.comment_required | اكتب السبب ليعرفه مقدّم الطلب. | Write the reason so the requester knows. |
| approvals.no_undo | لا يمكن التراجع عن القرار بعد تأكيده. | A decision can't be undone once confirmed. |
| approvals.decided | تم تسجيل قرارك: {decision}. | Your decision was recorded: {decision}. |
| approvals.self_blocked | لا يمكنك البت في طلب قدّمته بنفسك. | You can't decide on a request you submitted yourself. |
| approvals.open_to_act | فتح للإجراء | Open to act |
| approvals.empty | لا توجد طلبات بانتظارك. عمل ممتاز! | Nothing waiting for you. Nice work! |
| approvals.empty_filter | لا توجد طلبات تطابق الفلاتر. | No requests match the filters. |

RTL: row action buttons at inline-end of the row; checkbox at inline-start; the "⋯" menu after the buttons.
A11y: each row checkbox named "تحديد {type} {employee}"; row buttons named "اعتماد طلب {number}" (not just
"اعتماد" repeated); after a row decision, focus moves to the next row (not to the top); bulk toolbar is announced
when it appears; overdue = icon + text.

## 5. Request detail + timeline — `/requests/:id` (same page for requester, approver, HR)
```
┌ طلب إجازة · R-000124                     الحالة: قيد الموافقة (الخطوة 1 من 2) ┐
│ ┌ تفاصيل الطلب ─────────────────────┐ ┌ مسار الموافقة ─────────────────────┐ │
│ │ مقدّم الطلب: موظف (اسم تجريبي)     │ │ ● 1 المدير المباشر — بانتظار القرار │ │
│ │ النوع · التواريخ · المدة …        │ │   منذ يومين · المدة المحددة يومان    │ │
│ │ (fields from the module)          │ │ ○ 2 مدير الموارد البشرية            │ │
│ │ المرفقات                           │ └────────────────────────────────────┘ │
│ └───────────────────────────────────┘                                        │
│ ┌ السجل ─────────────────────────────────────────────────────────────────┐   │
│ │ 05 ديسمبر 2026 · 10:20 ص أُرسل الطلب — موظف (اسم تجريبي)                    │   │
│ │ 04 ديسمبر 2026 · 4:05 م  إعادة للتعديل — أحمد (تجريبي) — «أرفق التقرير»   │   │
│ │ 03 ديسمبر 2026 · 9:00 ص  أُرسل الطلب                                        │   │
│ └────────────────────────────────────────────────────────────────────────┘   │
│ (actor only) ⟨ تعليق ⟩  [ اعتماد ] [ إعادة للتعديل ] [ رفض ]  ⋯ تفويض         │
│ (requester, not final) [ إلغاء الطلب ]   (RETURNED) [ تعديل وإعادة إرسال ]   │
└──────────────────────────────────────────────────────────────────────────────┘
```
- Timeline = append-only history (spec §6), newest first, includes RETURNED → resubmit cycles (history kept, spec §12),
  delegations, escalations and auto-skips with the reason ("تم التخطي تلقائياً بعد تجاوز المدة").
- Delegate: dialog → pick user + optional comment; only if delegation is allowed (spec §7).
- **Mirrored request (source = any connector, not native)**: banner `approvals.mirror.banner`; fields read-only; decision buttons open the
  **confirmed-action** dialog: preview of what will be sent to the source system → [تأكيد وإرسال] → result after
  read-back (success / failed with reason) → logged (CONSTRAINTS 26). Edit attempts are impossible in the UI and the
  server rejects them (spec §12).

| State | Behavior |
|-------|----------|
| Loading | Two-column skeleton + 3 timeline rows |
| Empty | N/A (a request always has ≥ 1 history entry) |
| Error — load | Pattern. Error — decision conflict (someone else decided first / step moved) → `approvals.conflict` + reload |
| Denied | Not requester / actor / HR scope → README Denied (do not reveal whether the request exists: same page as 404) |

| Key | Arabic | English |
|-----|--------|---------|
| request.detail.details | تفاصيل الطلب | Request details |
| request.detail.chain | مسار الموافقة | Approval path |
| request.detail.history | السجل | History |
| request.detail.requester | مقدّم الطلب | Requested by |
| request.detail.attachments | المرفقات | Attachments |
| request.step.waiting | بانتظار القرار | Waiting for a decision |
| request.step.waiting_since | منذ {duration} · المدة المحددة {sla} | For {duration} · Time limit {sla} |

`{duration}` and `{sla}` are NOT raw numbers: each is a phrase rendered first with the README §4 `unit.*` keys.
`{sla}` = `unit.days` (SLA is whole days, spec §6). `{duration}` = `unit.hours` while < 24 h, else `unit.days`
(rounded down; < 1 h → `unit.less_than_hour`). The outer sentence then inserts the phrase as a noun — no agreement issue.
| request.step.upcoming | لم تبدأ بعد | Not started yet |
| request.history.submitted | أُرسل الطلب | Request submitted |
| request.history.resubmitted | أُعيد إرسال الطلب بعد التعديل | Resubmitted after changes |
| request.history.decision | {decision} — {actor} | {decision} — {actor} |
| request.history.escalated | صُعِّد إلى {actor} بعد تجاوز المدة المحددة | Escalated to {actor} after the time limit passed |
| request.history.auto_skipped | تم التخطي تلقائياً بعد تجاوز المدة المحددة | Skipped automatically after the time limit passed |
| request.history.delegated | تفويض من {from} إلى {to} | Delegated from {from} to {to} |
| request.history.no_manager | لا يوجد مدير مباشر، فأُحيل إلى مدير الموارد البشرية | No direct manager, so it was sent to the HR admin |
| approvals.delegate.pick | فوّض إلى | Delegate to |
| approvals.conflict | تغيّرت حالة هذا الطلب قبل حفظ قرارك (ربما بتّ فيه شخص آخر). حدّث الصفحة لترى آخر حالة. | This request changed before your decision was saved (someone else may have decided). Refresh to see the latest. |
| action.refresh | تحديث | Refresh |
| approvals.mirror.banner | هذا الطلب من {source} ويُعرض للاطلاع. أي قرار تتخذه هنا يُرسل إلى {source} بعد تأكيدك، ثم نتحقق من وصوله. | This request comes from {source} and is shown for reference. Any decision you take here is sent to {source} after you confirm, and then we check it arrived. |
| approvals.mirror.preview | سيتم إرسال ما يلي إلى {source}: | The following will be sent to {source}: |
| approvals.mirror.confirm | تأكيد وإرسال | Confirm and send |
| approvals.mirror.success | تم تنفيذ القرار في {source} وتأكّدنا من وصوله. | The decision was applied in {source} and we verified it. |
| approvals.mirror.failed | لم يتم تنفيذ القرار في {source}: {reason}. لم يتغير شيء. | The decision wasn't applied in {source}: {reason}. Nothing was changed. |

RTL: the approval-path stepper is vertical (no mirroring issue); on wide screens details are at inline-start and the
path at inline-end. Timeline times in both calendars per preference.
A11y: stepper is an `<ol>` with each step's state in text ("الخطوة 1، بانتظار القرار"); current step has
`aria-current="step"`; the timeline is an `<ol>` with `<time datetime>`; decision buttons are in a labelled group
"قرارك"; reject/return open a dialog whose comment field is required and focused.

## 6. Alerts (spec §9) — copy only (delivery surfaces are the Today board / notifications)
| Key | Arabic | English |
|-----|--------|---------|
| alert.approval.overdue | طلب {type} لـ{employee} تجاوز المدة المحددة ({days, plural, one {يوم واحد} two {يومان} few {# أيام} many {# يوماً} other {# يوم}}) وينتظر قرارك. | A {type} request for {employee} is past its time limit ({days, plural, one {# day} other {# days}}) and waiting for you. |
| alert.request.returned | أُعيد طلبك ({type}) للتعديل: «{comment}». | Your {type} request was returned for changes: "{comment}". |
| alert.request.approved | تم اعتماد طلبك ({type}). | Your {type} request was approved. |
| alert.request.rejected | تم رفض طلبك ({type}): «{comment}». | Your {type} request was rejected: "{comment}". |

Note for claude-web: never build Arabic sentences by inserting a decision word into a template (verb forms and
agreement change) — one key per decision, as above.
