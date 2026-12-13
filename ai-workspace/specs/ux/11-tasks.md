# 11 — Tasks: manual tasks, automatic follow-up tasks, proof of completion, list and board, templates and rules

> Card T-0148 (backend part A, web part B) · Status: DRAFT v1.0 for build (claude-ux, 2026-12-13) · Conventions,
> states, terms: README.md · Sources: approvals engine (05, 10 §3.5 «بعد الاعتماد»), notifications (migration 0028),
> Today board, modules loans / custody / letters / discipline / payroll / eos, the private behaviour map (read for
> behaviour only). Our own design, wording and structure (CONSTRAINTS rule 20).
> **[A#]** assumption · **[D#]** decision for orch (§12) · «to confirm» = labour-law point for claude-research.

## 0. Why this module, and the one rule that makes it better
A task is "something a person must do, by a date, about something". Most tasks in an HR system are not typed by
hand: they appear because something happened (a loan was approved, a custody item must be handed over, a payroll
run must be paid, a new employee starts). The weak point in common practice is that **"done" is only the
assignee's word**: a letter task can be ticked while no letter exists.

**Rule P (proof):** when a task is linked to a record that has a state (a loan, a custody item, a letter, a
violation objection, a payroll run, an end-of-service case…), the task **cannot be ticked by hand**. It closes by
itself when that record reaches the target state, and the task shows «مُثبتة بالسجل» with a link to the record.
Only a holder of `tasks.task.close_unproven` may close it without proof, with a reason; such tasks carry the
badge «أُغلقت دون إثبات» everywhere and are counted in a report (§9.3). **[D1]**

**Rule S (who is who):** every task shows four people separately, never one overloaded "employee" field:
| Field | Arabic label | Meaning |
|-------|--------------|---------|
| subject | الموظف المعني | the employee the task is about (the borrower, the new hire, the person leaving) |
| requester | مقدّم الطلب | who submitted the originating request (may differ from the subject: «نيابةً عن») |
| creator | أنشأها | a person (manual task) or «النظام» + the rule name (automatic task) |
| assignee | المكلَّف | a person, or a role pool («مسؤول الرواتب») until someone takes it |
For automatic tasks the subject comes from the source record, not from the request submitter. **[D2]**

## 0.1 Who uses it
| Person | Job | Where |
|--------|-----|-------|
| Any user (incl. employee) | See and do the tasks given to me; give a task to someone in my reach | §1, §3, §4 |
| Manager | Give tasks to my team, follow tasks I gave, see my team's overdue work | §1 «أسندتها», §2 |
| HR / payroll / finance officer | Do the follow-up work the system opens (pay a loan, hand over a laptop, issue a letter, pay a run) | §1, §3 |
| HR admin | Define templates and automatic rules; see all tasks in reach; close without proof when justified | §6, §7, §1 «الكل» |
| Auditor | See which tasks were closed without proof and how late tasks were | §9.3 |

## 0.2 Task states (one vocabulary everywhere)
| Code | Arabic | English | Notes |
|------|--------|---------|-------|
| OPEN | جديدة | New | created, nobody started |
| IN_PROGRESS | قيد التنفيذ | In progress | assignee pressed «بدء» (optional step) |
| WAITING | بانتظار | Waiting | assignee waits for someone else; reason required (0–300) |
| DONE | منجزة | Done | closed by proof, by checklist, or by the assignee's tick (manual tasks only) |
| CANCELLED | ملغاة | Cancelled | by creator / manager-of-task, or automatically when the source is cancelled (a request withdrawn) |
Derived flags (not states): **overdue** «متأخرة» (today > due and not DONE/CANCELLED) · **due soon** «تستحق قريباً»
(due within 2 days) · **pool** «غير مُسندة لشخص» (assignee is a role, nobody took it).
Proof chip on DONE: «مُثبتة بالسجل» (record reached target) · «اكتملت القائمة» (all checklist items) ·
«بإفادة المكلَّف» (manual tick, allowed only without a linked-record rule) · «أُغلقت دون إثبات» (override).

---

## 1. Tasks list — `/tasks`
```
┌ المهام ──────────────────────────────────────────────── [ + مهمة جديدة ] [ ⋮ ] ┐
│ ( مهامي 7 ) ( أسندتها 4 ) ( الكل )             عرض: [☰ قائمة] [▦ لوحة]            │
│ بحاجة لانتباه: [ متأخرة 2 ] [ اليوم 1 ] [ غير مُسندة لشخص 3 ]                    │
│ ⟨ 🔍 عنوان أو رقم أو موظف ⟩  الحالة ▾  المصدر ▾  الأولوية ▾  الاستحقاق ▾  المكلَّف ▾ │
│ ☐ العنوان                          الموظف المعني    المصدر      الاستحقاق    الحالة   │
│ ☐ صرف سلفة — 5,000.00 ر.س          فهد (تجريبي)     سلفة #L-118  15 ديسمبر    جديدة    │
│   ⓘ تُغلق تلقائياً عند تسجيل الصرف                  أولوية عالية  متأخرة يوماً واحداً  │
│ ☐ تسليم حاسب محمول                   نورة (تجريبي)    عهدة #C-042  اليوم        قيد التنفيذ│
│ ☐ تجهيز مكتب الموظف الجديد  ☑ 2/5    سلمان (تجريبي)   تعيين       18 ديسمبر    بانتظار  │
└────────────────────────────────────────────────────────────────────────────────────┘
```
| Control | Choices / default | Does | Who |
|---------|-------------------|------|-----|
| Tabs | «مهامي» (assignee = me, or a pool of a role I hold) default · «أسندتها» (creator = me, manual only) · «الكل» | switch view; count = open tasks | «الكل» only with `tasks.task.read` (reach: team / unit / company per role); hidden otherwise |
| View switch | قائمة (default) / لوحة | §2; choice remembered per user (local, per-viewer) | all |
| «بحاجة لانتباه» chips | overdue · due today · pool tasks of my roles | apply filter | hidden when 0 |
| Search | title, task number (`TSK-…`, LTR), subject name | server search | — |
| Filters | الحالة (multi, default: open states) · المصدر (يدوية، طلب، إجازة، سلفة، عهدة، خطاب، مخالفة، مسير رواتب، تعيين، إنهاء خدمة) · الأولوية · الاستحقاق (متأخرة، اليوم، هذا الأسبوع، بلا موعد، نطاق) · المكلَّف (in «الكل»/«أسندتها») · الموظف المعني · الكيان · طريقة الإثبات | URL-synced | — |
| Row | title (+ «☑ 2/5» checklist progress, + proof hint «تُغلق تلقائياً عند…» for linked tasks) · subject · source chip with record number (link) · due date (+ overdue line) · priority (text + icon, never colour only) · state badge | §3 | read |
| Row checkbox + bulk bar | «إعادة إسناد» · «تغيير الاستحقاق» · «إلغاء» (manual tasks only) | dialog per action; result toast «تم تحديث 3 مهام، وتعذّر 1» + details | `tasks.task.manage` in reach, or creator |
| ⋮ | «القوالب» (§6) · «المهام التلقائية» (§7) · «تقرير المهام» (§9.3) · «تصدير CSV» (no comments, no details text) | — | per permission |
States: skeleton rows · Empty per tab: «مهامي» `tasks.empty.mine` (positive) · «أسندتها» `tasks.empty.given` + [مهمة جديدة] ·
«الكل» `tasks.empty.all` · filtered empty `tasks.empty.filtered` + [مسح التصفية] · Error (README §3) · Denied («الكل» deep link).
Mobile 390: cards (title, subject, due line, state badge, proof hint); tabs as a segmented control; filters in a
bottom sheet «تصفية (2)»; [+] as a floating action button with the label «مهمة جديدة» (not icon only).

## 2. Board view — `/tasks?view=board`
Columns: جديدة · قيد التنفيذ · بانتظار · منجزة (last 14 days only, link «عرض الأقدم») . Cards as in the mobile list.
| Interaction | Rule |
|-------------|------|
| Drag a card to another column | = the matching action (§3.2). Drop on «منجزة» for a task under Rule P → refused, card returns, toast `tasks.err.needs_proof` with [فتح السجل]. Drop on «بانتظار» → reason dialog |
| Keyboard / screen reader | every card has a «نقل إلى ▾» menu (same actions); drag is never the only way (WCAG 2.5.7) |
| Column header | count; «منجزة» shows proof chips on its cards |
| Grouping ▾ | الحالة (default) · الأولوية · المكلَّف (only in «الكل»/«أسندتها») |
Mobile 390: one column at a time with a status segmented control at the top; «نقل إلى» menu on each card; no drag.

## 3. Task page — `/tasks/:id` (drawer from the list on wide screens, full page on mobile and deep links)
```
┌ المهام › صرف سلفة — 5,000.00 ر.س   TSK-2026-000231 ───────── [ إجراءات ▾ ] ┐
│ الحالة: جديدة · متأخرة يوماً واحداً · أولوية عالية                               │
│ ┌ كيف تُنجز هذه المهمة ───────────────────────────────────────────────┐      │
│ │ تُغلق تلقائياً عندما تُسجَّل السلفة «مصروفة» مع إثبات الدفع.            │      │
│ │ [ فتح السلفة L-118 ]                                                │      │
│ └─────────────────────────────────────────────────────────────────────┘      │
├ التفاصيل ───────────────────────┬ الأشخاص ──────────────────────────────────┤
│ المصدر: سلفة L-118 (معتمدة)      │ الموظف المعني: فهد (تجريبي)                  │
│ الاستحقاق: 15 ديسمبر 2026         │ مقدّم الطلب: فهد (تجريبي)                    │
│ التكرار: لا                       │ أنشأها: النظام · قاعدة «صرف السلف المعتمدة»   │
│ الوصف: …                         │ المكلَّف: دور «مسؤول المالية» [ استلام المهمة ] │
├ قائمة التحقق (0/2) ──────────────────────────────────────────────────────────┤
│ ☐ مطابقة الآيبان مع ملف الموظف   ☐ رفع إثبات التحويل                           │
├ المرفقات ──────────── (after T-0111) ─────────────────────────────────────────┤
├ التعليقات (2) ─────────────────────────────────────────────────────────────────┤
│ ⟨ اكتب تعليقاً… استخدم @ للإشارة إلى شخص ⟩                     [ إرسال ]          │
├ السجل الزمني ▾ ──────────────────────────────────────────────────────────────┤
└──────────────────────────────────────────────────────────────────────────────┘
```
### 3.1 Sections
| Section | Content | Rules |
|---------|---------|-------|
| Header | title · number (LTR) · state badge · overdue / due soon line · priority | — |
| «كيف تُنجز هذه المهمة» | one of: (a) Rule P text from the rule's target (`tasks.proof.record`, e.g. «تُغلق تلقائياً عندما …») + [فتح {record}] · (b) «تُنجز عند اكتمال قائمة التحقق» · (c) «يضع المكلَّف علامة الإنجاز» | always shown, so nobody guesses |
| Linked record card | record type + number + its current state + 1–3 key facts (amount, item, period); [فتح] | facts and link only if the viewer may read that record; otherwise `tasks.record.no_access` («السجل المرتبط خارج صلاحياتك») — the task itself stays readable **[D3]** |
| الأشخاص | Rule S four fields; subject links to the employee profile if in reach | — |
| قائمة التحقق | items (1–200 chars), each tick audited with who/when; add/edit/reorder by creator or assignee while not DONE | if the task's proof mode is CHECKLIST, the last tick closes the task (confirm `tasks.checklist.last`) |
| المرفقات | list + [إضافة مرفق] | **after T-0111** (file storage); until then the section is hidden **[D4]** |
| التعليقات | newest last; @mention → notification `TASK_MENTION`; edit own comment within 15 min, shows «(معدّل)»; delete own → «حُذف التعليق» placeholder | text 1–2000; never in notifications, logs or exports |
| السجل الزمني | created (by whom / which rule), assigned, taken, reassigned (from → to, reason), due changed, state changes, checklist ticks, reminders sent, proof received («وصل الإثبات: السلفة مصروفة») | read |

### 3.2 Actions (menu «إجراءات ▾»; on mobile a sticky bottom bar with the one primary action + «المزيد»)
| Action | Shown when | Dialog / rule | Who |
|--------|-----------|---------------|-----|
| «استلام المهمة» (primary) | assignee is a role pool and I hold that role | assigns to me; timeline event | role members |
| «بدء التنفيذ» | OPEN, I am assignee | → IN_PROGRESS | assignee |
| «تم الإنجاز» (primary) | not under Rule P and not CHECKLIST mode | confirm only if checklist has unticked items (`tasks.done.unticked`) → DONE «بإفادة المكلَّف» | assignee |
| «فتح {record}» (primary under Rule P) | Rule P | opens the record page where the real action is done | assignee |
| «بانتظار…» | OPEN / IN_PROGRESS | reason 1–300 (shown in the list) | assignee |
| «إعادة فتح» | DONE manual / CANCELLED, within 30 days | reason; not for Rule P tasks closed by proof (the record decides) | creator, `tasks.task.manage` |
| «إعادة إسناد» | not DONE/CANCELLED | pick person (in creator's reach) or role; reason 0–300; old assignee notified | creator, assignee (hand back to pool or pass on — only if the rule allows **[D5]**), `tasks.task.manage` |
| «تذكير» | not DONE/CANCELLED, assignee ≠ me | sends `TASK_REMINDER` now; at most once per 24 h per task (button shows «أُرسل تذكير قبل 3 ساعات» when blocked) | creator, `tasks.task.manage` |
| «تعديل» | manual task, not DONE | title, details, due, priority, checklist; due change is logged | creator |
| «إغلاق دون إثبات» | Rule P task, not DONE | reason 10–500 required; confirm `tasks.close_unproven.confirm`; badge forever; audit event | `tasks.task.close_unproven` |
| «إلغاء المهمة» | manual task (creator) or automatic task (`tasks.task.manage`) | reason; assignee notified | creator / manage |
| «إيقاف التكرار» | task belongs to a series | stops future occurrences; this one stays | creator |
| «نسخ الرابط» | always | — | read |
Errors: 409 `NEEDS_PROOF` → `tasks.err.needs_proof`; 409 `STATE_CHANGED` (someone else acted) → toast + reload;
403 → Denied inline; 404 / out of reach → 404 page (no hint the task exists).
States: Loading skeleton · Error · Not found · Denied.

## 4. New task — dialog «مهمة جديدة» (full page on mobile)
| Field | Choices / default | Rules |
|-------|-------------------|-------|
| من قالب (optional) | template picker (§6), searchable | fills the fields below; user may change them |
| العنوان * | text | 3–200 |
| التفاصيل | multiline | 0–4000; plain text with line breaks and links |
| المكلَّف * | (•) شخص ▾ (people picker: users in my reach + myself) · ( ) دور ▾ (pool; any company role, incl. custom roles of spec 06) | a manager without `tasks.task.create_any` may assign only to own reach (team) and to himself **[D6]**; employees may assign only to themselves and their direct manager **[D6]** |
| الموظف المعني | employee picker (in my reach) | optional; shown as Rule S «الموظف المعني» |
| ربط بسجل | type ▾ (طلب، سلفة، عهدة، خطاب، مخالفة) + record picker filtered by the subject | optional; manual tasks linked this way get the record card but **not** Rule P unless «أغلِقها تلقائياً عند…» is ticked and the record type offers a target state (list per type in §8) |
| الاستحقاق | date (Hijri · Gregorian picker) + optional time | optional; past date refused |
| الأولوية | منخفضة · عادية (default) · عالية · عاجلة | — |
| قائمة التحقق | add items | 0–50 items |
| التكرار | لا يتكرر (default) · يومياً · أسبوعياً (أيام ▾) · شهرياً (يوم ▾) · سنوياً · مخصص (كل N أيام) + ينتهي: أبداً / بعد N مرات / في تاريخ | next occurrence is created on its own due date minus the lead time (default 3 days); open earlier occurrences stay open **[D7]** |
| المرفقات | — | after T-0111 |
Buttons: [إنشاء المهمة] · [إنشاء وإضافة أخرى] · [إلغاء]. On save: assignee gets `TASK_ASSIGNED` (role pool: every
member gets it once). Validation per README §3. Copy for the assignee hint when the chosen person has no reach on
the linked record: `tasks.warn.assignee_no_access` (warning, not a block).

## 5. Reminders, overdue and escalation (system behaviour, shown in the UI)
| Moment | Who gets what | Setting (spec 08 section «المهام») |
|--------|---------------|-------------------------------------|
| Created / assigned | assignee (or each pool member): `TASK_ASSIGNED` | — |
| 1 day before due | assignee: `TASK_DUE_SOON` | `tasks.remind_before_days` (0–7, default 1) |
| On the due day (09:00 tenant time) | assignee: `TASK_DUE_TODAY` | — |
| Overdue | assignee: `TASK_OVERDUE` on day 1, then every `tasks.overdue_repeat_days` (default 3) | 1–14 |
| Overdue ≥ `tasks.escalate_after_days` (default 3; 0 = off) | creator (manual) or the rule's escalation role (automatic; default HR admin); for pool tasks: the role's escalation target | Today board alert «مهام متأخرة» with count |
| Manual «تذكير» | assignee: `TASK_REMINDER` | — |
| Done | creator (manual tasks) `TASK_DONE` | — |
| Mention in a comment | mentioned user: `TASK_MENTION` (only if he can read the task) | — |
Notifications carry the task title and number only (titles of automatic tasks are built from templates without
sensitive words — §8 titles; no amounts in violation tasks, no comment text). Due dates count calendar days; the
time is tenant timezone. **[D8]**

## 6. Templates — `/tasks/templates` (`tasks.template.manage`)
List: name · used by (manual / rule count) · last edited · [تعديل] · ⋮ (نسخ، أرشفة). [+ قالب جديد].
Template fields: name (ar/en) · title pattern with placeholders from a fixed list (`{employee}`, `{record_number}`,
`{date}`) · details · default priority · due «بعد N أيام من الإنشاء» (0–365) · default assignee (person / role /
«المدير المباشر للموظف المعني») · checklist items. Archiving keeps existing tasks. Empty: `tasks.tpl.empty` + [+ قالب جديد].
Seed templates (editable, our own wording): «تجهيز مكتب وجهاز موظف جديد», «إنشاء حسابات الأنظمة», «جلسة تعريف
بالشركة», «تجديد وثيقة قاربت على الانتهاء», «استلام عهدة من موظف مغادر».

## 7. Automatic tasks — `/tasks/rules` (`tasks.rule.manage`)
```
┌ المهام التلقائية ────────────────────────────────────────────────────────────┐
│ الحدث                         المهمة                     المكلَّف         مفعّلة │
│ اعتماد سلفة                    صرف السلفة                 مسؤول المالية     [●] │
│ اعتماد طلب خطاب                إصدار الخطاب               أخصائي موارد بشرية [●] │
│ تعيين موظف جديد                خطة التعيين (6 مهام)        حسب كل مهمة       [●] │
└─────────────────────────────────────────────────────────────────────────────┘
```
Each row = one rule. Rule editor (drawer):
| Field | Choices / default | Rules |
|-------|-------------------|-------|
| الحدث | from the catalog in §8 (read-only for seeded rules; custom request types come from spec 10 §3.5) | — |
| الشرط (optional) | الكيان · الوحدة · نوع الطلب / نوع الإجازة / نوع العهدة · مبلغ أكبر من | same condition builder as spec 05/10 |
| المهمة | template ▾ or inline title/details/checklist | — |
| المكلَّف | role · person · «المدير المباشر للموظف المعني» · «الموظف المعني نفسه» · «من اعتمد الطلب» (last approver) | if the assignee can't read the source record → warning `tasks.rule.warn_access` |
| الاستحقاق | N days after the event (default per §8) or «في تاريخ الحدث» (start date, last working day) ± N | — |
| الإثبات | fixed by the event (§8 «Proof») and shown read-only; for events without a record state: «قائمة التحقق» or «إفادة المكلَّف» | Rule P can't be turned off for events that have a target state **[D1]** |
| التصعيد | role ▾ (default مدير الموارد البشرية) + after N days | — |
| مفعّلة | switch | off = no new tasks; open ones stay |
Saving shows «تُطبَّق على الأحداث الجديدة فقط». Rule changes are audited. A plan (onboarding / offboarding) is a rule
with several tasks (an ordered list of task lines, each with its own assignee, due and proof) — §8.2.

## 8. Event catalog — what opens a task automatically, and what proves it is done
### 8.1 Single-task events (seeded, on by default unless noted)
| Event | Default task title (ar) | Default assignee | Default due | Proof (Rule P target) |
|-------|-------------------------|------------------|-------------|-----------------------|
| Request (any type, incl. custom) finally approved, with «إنشاء مهمة متابعة» set in spec 10 §3.5 | from the type's follow-up template | as set on the type | as set | the request type has no record → checklist / assignee tick (spec 10 «يتطلب تأكيد التنفيذ» = checklist with at least one item) |
| Leave approved with a delegate (`delegate_user_id`) | «تسليم أعمال {employee} خلال الإجازة» | the employee on leave (subject) | day before leave start | checklist (handover items) |
| Leave approved with ticket / exit re-entry visa flag | «إصدار تذكرة / تأشيرة إجازة {employee}» | role «أخصائي موارد بشرية» | 5 days before leave start | assignee tick + attachment after T-0111 (no ticket record yet) **[A1]** |
| Loan approved | «صرف سلفة {employee}» | role «مسؤول المالية» (seed custom role; fallback HR admin) | +3 days | loan `disbursed_at` set (new in spec 13 §4 «تسجيل الصرف» with payment reference) |
| Loan instalment postponed / rescheduled (spec 13) | «مراجعة جدول سلفة {employee}» | payroll officer role | before the next payroll cut-off | loan schedule version confirmed (spec 13) — off by default |
| Letter request approved | «إصدار خطاب {letter_type} لـ{employee}» | HR officer role | +2 days | letter state `ISSUED` (the letters module produces the document; no "issued" without a file) |
| Custody request approved (new in spec 13 §7) | «تسليم عهدة {item_type} لـ{employee}» | custody officer role | +3 days | an assignment for that request exists **and** its `acknowledged_at` is set (receipt confirmed by the employee or a signed form — spec 13 §8) |
| Custody return requested (spec 13 §9) | «استلام عهدة {item_type} من {employee}» | custody officer role | requested return date | assignment `RETURNED` (condition recorded); LOST / DAMAGED also closes it and opens the charge decision of spec 13 §10 |
| Violation recorded (spec 09) | «تقديم إفادتك في مخالفة مسجّلة» (to the employee, no type, no amount) | the subject employee | `statement_due_on` | statement submitted **or** window ended (task then closes as «انتهت المهلة», not «منجزة») |
| Violation objection filed | «الرد على اعتراض» | role holding `discipline.objection.decide` (pool) | `answer_due_on` | objection decided |
| Payroll run calculated | «مراجعة مسير رواتب {month}» | payroll officer role | +2 days | run reaches `REVIEWED` (sent for approval — a person's click) |
| Payroll run approved | «تحويل رواتب {month} وقفل المسير» | finance role | pay date (setting `payroll.pay_day`, else +2 days) | run `LOCKED` by a person in payroll (payroll confirmation stays manual; the task never locks anything) |
| Document of an employee expires in ≤ N days (spec 12 §5) | «تجديد {document_type} لـ{employee}» | HR officer role (or the employee for self-held documents) | expiry date − 7 | a newer document of the same type with a later expiry is saved |
| Attendance correction requested | — | not a task: it is an approval (05) | — | — |
### 8.2 Plans (several tasks from one event)
| Event | Plan (seed lines; HR edits) | Proof per line |
|-------|-----------------------------|----------------|
| New employee created with a start date («تعيين», people `employment_events` HIRE) | 1 إعداد عقد العمل وتوقيعه (HR) → assignee tick until contracts get a signed state **[A2]** · 2 تسجيل الموظف في التأمينات الاجتماعية (HR) → assignee tick, «to confirm» with GOSI integration later · 3 تجهيز الجهاز والحسابات (IT role) → checklist · 4 تسليم العهد (custody officer) → every planned item has an assignment with `acknowledged_at` set · 5 جلسة تعريف (direct manager) → tick · 6 مراجعة نهاية فترة التجربة (direct manager, due start + 80 days, «to confirm» 90-day probation rule) → tick | per line |
| End of service case opened (EOS settlement DRAFT created) — «إخلاء الطرف» | 1 استلام كل العهد (custody officer) → `GET /v1/custody/employees/{id}/clearance` says `cleared`, or every open item is charged / waived in the EOS case (existing T-0125 rule) · 2 تسوية السلف (payroll) → no ACTIVE loan, or the EOS case carries the free balance (existing `loans::settlement`, spec 13 §6) · 3 إقفال الطلبات المفتوحة (HR) → no open requests of the subject · 4 نقل مهام الموظف واعتماداته (direct manager) → no open tasks assigned to the subject and no approval step waiting on him · 5 نقل المرؤوسين (HR) → no employee has him as manager · 6 إلغاء الحسابات في يوم العمل الأخير (IT) → user deactivated | per line, all record-proven except none |
Offboarding gate: the EOS case shows «إخلاء الطرف: 4 من 6» and **sending the settlement for approval (DRAFT →
PENDING_APPROVAL) is blocked while a line is open** — this widens today's custody-only gate (409 CUSTODY_OUTSTANDING) to
the whole plan; `eos.clearance.override` may send anyway with a reason (badge on the case). End-of-service
confirmation itself stays manual. **[D9]**
Automatic cancel: if the source is cancelled (request withdrawn, loan rejected after reopen, EOS case cancelled),
its open tasks go to CANCELLED with reason «أُلغي المصدر» and the assignee is notified.

## 9. Other places tasks appear
### 9.1 Today board and home
HR Today board: tile «مهام متأخرة (n)» and «غير مُسندة لشخص (n)» → `/tasks?…`. Employee home (spec 12 §1): card «مهامي»
with the 3 nearest due + [عرض الكل]. Nav item «المهام» with a badge = my overdue + due today (max «99+»).
### 9.2 Record pages
Every source record page (loan, custody item, letter, violation case, payroll run, EOS case, employee profile tab
«المهام») shows a small «المهام المرتبطة» panel: title · assignee · state · proof chip · link.
### 9.3 Tasks report — `/tasks/report` (`tasks.task.read` reach ALL or `reports.*` per spec 06)
Period filter (default this month). Figures: created · done on time · done late · open overdue · closed without
proof (list with reason, who, when) · average days to close by source. Export CSV (no comments/details).

## 10. Copy (Arabic first)
| Key | Arabic | English |
|-----|--------|---------|
| tasks.title | المهام | Tasks |
| tasks.tab.mine / given / all | مهامي / أسندتها / الكل | My tasks / Assigned by me / All |
| tasks.view.list / board | قائمة / لوحة | List / Board |
| tasks.new | مهمة جديدة | New task |
| tasks.state.open / in_progress / waiting / done / cancelled | جديدة / قيد التنفيذ / بانتظار / منجزة / ملغاة | New / In progress / Waiting / Done / Cancelled |
| tasks.flag.overdue | {n, plural, zero {متأخرة اليوم} one {متأخرة يوماً واحداً} two {متأخرة يومين} few {متأخرة # أيام} many {متأخرة # يوماً} other {متأخرة # يوم}} | {n, plural, =0 {Overdue today} one {# day overdue} other {# days overdue}} |
| tasks.flag.due_soon / pool | تستحق قريباً / غير مُسندة لشخص | Due soon / Not assigned to a person |
| tasks.priority.low / normal / high / urgent | منخفضة / عادية / عالية / عاجلة | Low / Normal / High / Urgent |
| tasks.source.manual / request / leave / loan / custody / letter / violation / payroll / onboarding / offboarding / document | يدوية / طلب / إجازة / سلفة / عهدة / خطاب / مخالفة / مسير رواتب / تعيين / إخلاء طرف / وثيقة | Manual / Request / Leave / Loan / Custody / Letter / Violation / Payroll / Onboarding / Clearance / Document |
| tasks.people.subject / requester / creator / assignee | الموظف المعني / مقدّم الطلب / أنشأها / المكلَّف | Employee concerned / Requested by / Created by / Assignee |
| tasks.creator.system | النظام · قاعدة «{rule}» | System · rule "{rule}" |
| tasks.proof.title | كيف تُنجز هذه المهمة | How this task gets done |
| tasks.proof.record | تُغلق تلقائياً عندما يصبح {record} «{state}». | Closes by itself when {record} becomes "{state}". |
| tasks.proof.checklist | تُنجز عند اكتمال قائمة التحقق. | Done when the checklist is complete. |
| tasks.proof.manual | يضع المكلَّف علامة الإنجاز عند الانتهاء. | The assignee marks it done when finished. |
| tasks.chip.proven / checklist / self / unproven | مُثبتة بالسجل / اكتملت القائمة / بإفادة المكلَّف / أُغلقت دون إثبات | Proven by record / Checklist complete / Marked by assignee / Closed without proof |
| tasks.record.no_access | السجل المرتبط خارج صلاحياتك. | The linked record is outside your access. |
| tasks.action.take / start / done / open_record / wait / reopen / reassign / remind / edit / close_unproven / cancel / stop_repeat / copy_link | استلام المهمة / بدء التنفيذ / تم الإنجاز / فتح {record} / بانتظار… / إعادة فتح / إعادة إسناد / تذكير / تعديل / إغلاق دون إثبات / إلغاء المهمة / إيقاف التكرار / نسخ الرابط | Take task / Start / Mark done / Open {record} / Waiting… / Reopen / Reassign / Remind / Edit / Close without proof / Cancel task / Stop repeating / Copy link |
| tasks.err.needs_proof | لا تُغلق هذه المهمة يدوياً؛ تُغلق عند اكتمال الإجراء في السجل المرتبط. | This task can't be closed by hand; it closes when the action is completed on the linked record. |
| tasks.err.state_changed | تغيّرت حالة المهمة للتو، أُعيد تحميلها. | The task just changed, so it was reloaded. |
| tasks.done.unticked | بقيت بنود غير مكتملة في قائمة التحقق. هل تريد إنجاز المهمة رغم ذلك؟ | Some checklist items are not ticked. Mark the task done anyway? |
| tasks.checklist.last | هذا آخر بند، وبإكماله تُنجز المهمة. | This is the last item; ticking it completes the task. |
| tasks.close_unproven.confirm | ستُغلق المهمة دون وصول الإثبات من السجل، ويظهر ذلك عليها وفي تقرير المهام. اكتب السبب. | The task will close without proof from the record; this stays visible on it and in the tasks report. Write the reason. |
| tasks.remind.sent / blocked | أُرسل التذكير. / أُرسل تذكير قبل {time}، ويمكن الإرسال مرة كل 24 ساعة. | Reminder sent. / A reminder was sent {time} ago; one every 24 hours. |
| tasks.wait.reason | سبب الانتظار | What are you waiting for? |
| tasks.warn.assignee_no_access | المكلَّف لا يملك صلاحية عرض السجل المرتبط، وقد لا يستطيع إنجاز المهمة. | The assignee can't view the linked record and may not be able to complete the task. |
| tasks.rule.warn_access | بعض المكلَّفين بهذا الدور لا يملكون صلاحية على سجلات هذا الحدث. | Some holders of this role can't access records of this event. |
| tasks.rule.new_only | تُطبَّق التعديلات على الأحداث الجديدة فقط. | Changes apply to new events only. |
| tasks.cancel.source | أُلغي المصدر. | The source was cancelled. |
| tasks.closed.window | انتهت المهلة | Window ended |
| tasks.empty.mine | لا توجد مهام عليك الآن. | Nothing on your list right now. |
| tasks.empty.given | لم تُسند أي مهمة بعد. | You haven't assigned any tasks yet. |
| tasks.empty.all | لا توجد مهام في نطاقك. | No tasks in your reach. |
| tasks.empty.filtered | لا توجد مهام تطابق التصفية. | No tasks match the filters. |
| tasks.tpl.empty | لا توجد قوالب بعد. | No templates yet. |
| tasks.repeat.* | لا يتكرر / يومياً / أسبوعياً / شهرياً / سنوياً / كل {n} أيام / ينتهي: أبداً / بعد {n} مرات / في {date} | Doesn't repeat / Daily / Weekly / Monthly / Yearly / Every {n} days / Ends: never / after {n} times / on {date} |
| tasks.bulk.result | {ok, plural, one {تم تحديث مهمة واحدة} two {تم تحديث مهمتين} few {تم تحديث # مهام} many {تم تحديث # مهمة} other {تم تحديث # مهمة}}، وتعذّر {failed}. | {ok, plural, one {# task updated} other {# tasks updated}}, {failed} failed. |
| notif.task_assigned / due_soon / due_today / overdue / reminder / mention / done / reassigned / cancelled | أُسندت إليك مهمة: {title} / مهمة تستحق غداً: {title} / مهمة تستحق اليوم: {title} / مهمة متأخرة: {title} / تذكير بمهمة: {title} / أُشير إليك في تعليق على مهمة: {title} / أُنجزت مهمة أسندتها: {title} / أُعيد إسناد مهمة: {title} / أُلغيت مهمة: {title} | Task assigned to you: {title} / Due tomorrow: {title} / Due today: {title} / Overdue: {title} / Reminder: {title} / You were mentioned on: {title} / A task you assigned is done: {title} / Task reassigned: {title} / Task cancelled: {title} |
Task titles from §8 are copy keys too (`tasks.auto.loan_disburse` …), rendered in the viewer's language.

## 11. Data, API and permissions (contract first — claude-backend)
### 11.1 Exists today
See the inventory note at the end of this section (§11.4).
### 11.2 New tables (all with `tenant_id`, RLS, isolation tests)
| Table | Key columns |
|-------|-------------|
| `tasks` | id, number (`TSK-YYYY-NNNNNN` per tenant), title, details, source_kind, source_id, subject_employee_id, requester_user_id, creator_user_id (null = system), rule_id, template_id, series_id, plan_run_id, assignee_user_id, assignee_role_id, state, waiting_reason, priority, due_on DATE, due_at TIMESTAMPTZ null, proof_mode (`RECORD`/`CHECKLIST`/`SELF`), proof_target (record type + state code), closed_by_proof bool, closed_unproven_reason, done_at, cancelled_reason, created_at, updated_at, version |
| `task_checklist_items` | task_id, position, text, done_at, done_by |
| `task_comments` | task_id, author_user_id, body (RLS; never logged), edited_at, deleted_at |
| `task_events` | task_id, kind, actor (user or system), from/to values (no free text except reasons), at |
| `task_templates` | name_ar/en, title_pattern, details, priority, due_offset_days, default assignee (kind + id), checklist JSON, archived_at |
| `task_rules` | event_code, condition JSON (same shape as approvals conditions), template_id or plan lines, assignee spec, due spec, escalation role + days, enabled, seeded bool |
| `task_series` | repeat rule (RRULE subset), next_due_on, ends_on / remaining, stopped_at |
### 11.3 Operations
| Method + path | Purpose | Permission |
|---------------|---------|------------|
| GET /v1/tasks?view=mine\|given\|all&state&source&priority&due&assignee&subject&entity&q&cursor | list (each item: Rule S fields, proof_mode, proof hint, overdue_days, checklist counts) | mine/given: any user; all: `tasks.task.read` (reach) |
| GET /v1/tasks/summary | counts for chips, nav badge, Today tiles | same |
| POST /v1/tasks | create manual task (incl. repeat) | `tasks.task.create` (employees: self + manager only **[D6]**) |
| GET /v1/tasks/{id} | detail + linked record summary (`record: {type, id, number, state, facts[]} \| {type, access:false}`) | assignee, creator, pool member, or `tasks.task.read` reach |
| PATCH /v1/tasks/{id} | edit (manual) — If-Match version | creator |
| POST /v1/tasks/{id}/{take\|start\|wait\|done\|reopen\|cancel\|close-unproven\|remind} | actions of §3.2; `done` on RECORD mode → 409 NEEDS_PROOF | per §3.2 |
| POST /v1/tasks/{id}/reassign | body {user_id \| role_id, reason} | per §3.2 |
| PUT/PATCH /v1/tasks/{id}/checklist[/{item}] | edit items / tick | creator / assignee |
| GET/POST /v1/tasks/{id}/comments, PATCH/DELETE …/{comment} | comments, mentions | readers of the task |
| GET /v1/tasks/{id}/events | timeline | readers |
| POST /v1/tasks/bulk | {ids, action, payload} → per-id result | per action |
| POST /v1/task-series/{id}/stop | stop repeating | creator |
| GET/POST/PUT /v1/task-templates[/{id}] , POST …/{id}/archive | templates | `tasks.template.manage` (read: `tasks.task.create`) |
| GET /v1/task-rules, PUT /v1/task-rules/{id}, POST /v1/task-rules | rules and plans | `tasks.rule.manage` |
| GET /v1/tasks/report?from&to | §9.3 figures | `tasks.task.read` reach ALL |
| GET /v1/{loans\|custody\|letters\|…}/{id}/tasks | §9.2 panels (or `GET /v1/tasks?source=loan&source_id=`) | per record read |
Engine (worker, ADR-0010 job queue): (1) on each catalog event → evaluate enabled rules in the same transaction as
the event (outbox) → create tasks idempotently (unique `rule_id + source_id + line`); (2) on each record state change
→ close tasks whose `proof_target` matches (`closed_by_proof = true`, event «وصل الإثبات»); (3) daily job at 00:15
tenant time: series occurrences, due-soon / due-today / overdue / escalation notifications.
Permissions (labels for spec 06): `tasks.task.read` «عرض المهام» (reach) · `tasks.task.create` «إنشاء مهام» ·
`tasks.task.create_any` «إسناد مهام لأي شخص في النطاق» · `tasks.task.manage` «إدارة المهام (إعادة إسناد، إلغاء)» (reach) ·
`tasks.task.close_unproven` «إغلاق المهام دون إثبات» (⚠ sensitive) · `tasks.template.manage` «إدارة قوالب المهام» ·
`tasks.rule.manage` «إدارة المهام التلقائية» · `eos.clearance.override` «تجاوز إخلاء الطرف» (⚠). Seed: EMPLOYEE gets
create (limited), MANAGER read (team) + create + manage (team), HR_OFFICER read/manage (company), HR_ADMIN all.
Settings (spec 08 section «المهام»): `tasks.remind_before_days` 1 · `tasks.overdue_repeat_days` 3 ·
`tasks.escalate_after_days` 3 · `tasks.repeat_lead_days` 3.

### 11.4 What exists today (inventory 2026-12-13) and what is missing
| Piece | Today | Missing for this spec |
|-------|-------|-----------------------|
| Tasks | nothing (no table, API or screen); spec 10 §3.5 keeps a hidden «إنشاء مهمة متابعة» row for T-0148 | everything in §11.2–§11.3 |
| Domain events | outbox (`jobs::publish`, `outbox_events`) — only `request.approved / rejected / cancelled` exist, published in the approvals decision transaction with `request_type_code`, `module`, `entity_ref` | new events: `loan.disbursed`, `custody.assignment.acknowledged / returned`, `letter.issued`, `violation.recorded / statement_submitted / window_closed`, `objection.submitted / decided`, `payroll.run.calculated / reviewed / approved / locked`, `employee.hired` (from `employment_events` HIRE), `eos.settlement.created / cancelled`, `document.expiring` — each module publishes its own in the same transaction |
| Notifications | `alerts::notify` (in-app only, idempotent, params ≤ 1 KiB, text built in the UI); bell + `/notifications` | kinds `TASK_*` and entity type `TASK`; `notificationHref` → `/tasks/{id}` |
| Today board | sections + daily `today.alerts.generate`; APPROVAL_PENDING_LONG etc. | tiles «مهام متأخرة», «غير مُسندة لشخص» |
| Exit gate | EOS blocks sending while custody is outstanding unless charged / waived (`CUSTODY_OUTSTANDING`) | plan-wide gate `CLEARANCE_OPEN` + `eos.clearance.override` |
| Onboarding | no checklist anywhere; `employment_events` HIRE exists | plan rule (§8.2) |
| Access | permission + scope + reach (SELF / TEAM / ASSIGNED, spec 06) | the `tasks.*` codes above; no new machinery |
| Files | none until T-0111 | attachments + proof files later **[D4]** |

## 11.5 Assumptions and points to confirm
- **[A1]** No ticket / exit re-entry visa record exists yet, so that leave task is tick-proven until one exists.
- **[A2]** Contracts have no "signed" state yet; the onboarding contract line is tick-proven until they do.
- «to confirm» (claude-research): probation length used for the onboarding review line (90 days, extendable by
  written agreement) and GOSI registration timing for new hires.
- Build order: part A can ship with manual tasks + the loan, letter, custody, violation and payroll events; plans
  (§8.2) and spec 13 events follow their own cards.

## 12. Decisions for claude-orch to check
| # | Decision | Why |
|---|----------|-----|
| D1 | Rule P: a task linked to a record with a target state closes only by that state; manual close needs `tasks.task.close_unproven` + reason, visible forever and reported | A ticked box is not proof; this is the main gap seen in common practice |
| D2 | Four separate people per task (subject, requester, creator, assignee); subject comes from the source record | "Employee" meaning the submitter misleads every list and report |
| D3 | A task is readable by its assignee even if the linked record is not; record facts hidden then | Task work must not leak record data; warning at assignment time |
| D4 | Attachments wait for T-0111 (file storage); section hidden until then | No safe upload path yet |
| D5 | Assignee may hand a task back to its pool or to someone in the creator's reach; rules can lock reassignment | Real work moves between officers |
| D6 | Employees may create tasks only for themselves and their direct manager; managers for their team; `create_any` for company-wide | Stops task spam across the company |
| D7 | Repeating tasks: next occurrence created N days before its due date; earlier ones stay open (and go overdue) | Missed work stays visible instead of being replaced |
| D8 | Due dates in calendar days, tenant timezone; working-day offsets later if HR asks | Simple and predictable for v1 |
| D9 | Exit clearance is a plan of record-proven tasks and blocks sending the EOS settlement for approval; override permission with reason. EOS confirmation stays manual | One owned exit flow, not two parallel ones that can drift |
| D10 | Violation-statement task closes as «انتهت المهلة» (not «منجزة») when the window ends without a statement | The employee's silence is not "done" |

## 13. Acceptance checks (with test ideas)
1. Loan approved → one task «صرف سلفة» for the finance pool (idempotent: re-delivered event makes no second task);
   «تم الإنجاز» is absent; POST done → 409 NEEDS_PROOF; recording disbursement on the loan closes it with
   «مُثبتة بالسجل» and a timeline event. (backend integration test + web test on the proof box)
2. Rule S: a loan requested by a manager on behalf of Fahd shows subject = Fahd, requester = manager, creator =
   النظام · rule name, assignee = pool. (API snapshot test)
3. Pool: two finance officers see the task; one takes it; the other sees it assigned and no take button; 409 on a
   late take. (concurrency test)
4. Close without proof: without permission → button hidden and API 403; with permission → reason required, badge
   shown in list, detail and report. (permission matrix test)
5. Manual task with checklist mode closes on the last tick; reopening within 30 days works; after 30 days refused.
6. Overdue: due yesterday → list line «متأخرة يوماً واحداً», `TASK_OVERDUE` once on day 1, again on day 4,
   escalation on day 3 to the creator; «تذكير» limited to once per 24 h. (job tests with a fixed clock)
7. Board: drag to «منجزة» on a Rule P card is refused with the message; keyboard «نقل إلى» menu gives the same
   actions; at 390 px one column at a time. (web tests + a11y check that drag is not the only way)
8. Exit plan: EOS case opened → 6 clearance tasks; returning the last custody item closes line 1 by proof; sending
   the settlement with an open line → 409 CLEARANCE_OPEN; override with reason works and shows a badge.
9. Linked record out of reach: assignee without loan read sees the task with `tasks.record.no_access`, no amount.
10. Isolation: tasks, comments, templates, rules, series of tenant A are invisible to tenant B (isolation registry);
    comments never appear in logs, notifications or CSV.
11. Repeat monthly on day 1, lead 3 days: occurrence created on the 28th/29th of the previous month; «إيقاف التكرار»
    stops the next one only.
12. Arabic and English, Hijri · Gregorian due dates, plurals 0/1/2/3–10/11–99/100 for overdue days, task number LTR.
