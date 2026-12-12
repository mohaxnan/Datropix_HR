# 09 — Violations: the full case (employee side and HR side), deadlines, objection, money, rule options, fines register

> Card T-0143 (web) on top of T-0142 (backend, in build — contract on branch `task/T-0142-discipline-employee-side`).
> Status: DRAFT v1.0 for build (claude-ux, 2026-12-12) · Conventions, states, terms: README.md
> Sources: migrations 0022 + 0025, T-0142 card decisions D1–D11 and its contract, `web/src/modules/discipline` and
> `me/MyViolationsPage`, knowledge/saudi-labor-rules.md **R-DP-01…08**. Our own design (CONSTRAINTS rule 20).
> **[A#]** assumption · **[D#]** decision for orch (§10). Free text of investigations/statements/objections is never
> logged, never in notifications, never in exports except where the law asks (fines register has no free text).

## 0. Who uses it, for what job
| Person | Job | Where |
|--------|-----|-------|
| HR officer (recorder) | Record a violation with the facts, inside the legal time limit, and the penalty the table gives (or a lighter one) | §2, §3 |
| Employee | Learn what he is charged with, give his statement, see the decision, acknowledge it, object once within the deadline, follow the answer | §7, §8 |
| Decision maker (approval chain) | Decide the penalty after the statement window | approvals inbox (05) + §3 |
| HR admin (`discipline.objection.decide`) | Answer objections within 15 days: accept, reduce, or reject with reasons | §4, §5 |
| Payroll officer | Know which penalties are held, deducted, under objection, or to be refunded | §3 money panel, §6 |
| HR admin / auditor | Keep the legal fines register (R-DP-07) and each employee's penalty sheet (R-DP-08) | §6.2, §6.3 |
| HR admin | Tune the rule table: on/off, penalty per occurrence, lighter-penalty allowed | §6.1 |

## 0.1 Case stages (derived for display; never stored by the UI) **[D1]**
| Stage | Arabic (badge) | Derived from | Next actor |
|-------|----------------|--------------|-----------|
| S1 | بانتظار إفادة الموظف | `PENDING_APPROVAL` and today ≤ `statement_due_on` and no statement | employee |
| S2 | بانتظار القرار | `PENDING_APPROVAL` and (statement submitted or window over) | decision maker |
| S3 | صدر القرار · مهلة الاعتراض مفتوحة | `APPROVED`, no objection, today ≤ `objection_deadline` | employee (optional) |
| S4 | اعتراض قيد النظر | objection `SUBMITTED` (badge adds «متأخر الرد» when `overdue`) | HR decider |
| S5 | نهائي | `APPROVED` and (deadline passed with no objection, or objection REJECTED / AMENDED / WITHDRAWN) | — (payroll) |
| S6 | أُلغي الجزاء بعد الاعتراض | objection `ACCEPTED` | — |
| S7 | لم يُعتمد الجزاء | `REJECTED` | — |
| S8 | ملغاة | `CANCELLED` | — |
Money status (separate chip, payroll truth): لا يوجد خصم · بانتظار الخصم · مجدول لشهر {month} · في مسير قيد الاحتساب ·
مخصوم · موقوف بسبب الاعتراض · مسترد/بانتظار الاسترداد {amount} · ملغى (contract `DeductionStatus` + `ON_HOLD` + refund fields).

## 0.2 Legal clocks the screens show (R-DP-03…06)
| Clock | Value | Shown where |
|-------|-------|-------------|
| Charge time limit | no charge for a violation discovered > 30 days ago (R-DP-04) | record form blocks with `disc.err.too_late_charge` |
| Statement window | `statement_due_on` (company setting, default 5 days, T-0142 D3); APPROVE refused while open (409 STATEMENT_WINDOW_OPEN) | case page, employee page, inbox note |
| Decision time limit | penalty within 30 days after the investigation ends (R-DP-04) → `decision_due_on` = later of statement submission / `statement_due_on` + 30 days **[A1]** | case page; list filter «قارب على انتهاء مهلة القرار» |
| Objection deadline | `objection_deadline` = notification + 30 days, official holidays not counted (R-DP-06, T-0142 D1) | employee page countdown, case page |
| Answer deadline | `answer_due_on` = submission + 15 days (R-DP-06) | objections queue, case page; overdue chip |
| After rejection | employee may go to the labour court within 30 days (outside the system) | employee page info box after REJECTED/AMENDED |
| Repeat window | earlier violations of the same type count only within 180 days of the previous notification (R-DP-05); accepted objections don't count (T-0142 D8) | record form preview, case facts |
| Monthly cap | fines deducted in one month ≤ 5 days' wage (R-DP-02) | money panel note when capped: `disc.money.capped` |

---

## HR side

## 1. Violations list — `/discipline/violations` (extends today's list)
```
┌ المخالفات ──────────────────────────────────────────── [ + تسجيل مخالفة ] [ ⋮ ] ┐
│ بحاجة لإجراء: [ بانتظار القرار 3 ] [ اعتراضات للرد 2 ] [ متأخرة 1 ] [ مهلة القرار قريبة 1 ] │
│ ⟨ 🔍 موظف ⟩  المرحلة ▾  النوع ▾  الكيان ▾  الوحدة ▾  الفترة ⟨ من – إلى ⟩  حالة الخصم ▾     │
│ الموظف          المخالفة                    تاريخها      المرحلة                الخصم        │
│ فهد (تجريبي)    التأخر عن الدوام · المرة 2   10 ديسمبر   بانتظار إفادة الموظف    —       ›   │
│                                             متبقٍ 3 أيام                                      │
│ نورة (تجريبي)   الغياب دون عذر · المرة 1     02 ديسمبر   اعتراض قيد النظر ⚠ متأخر الرد  موقوف ›│
└──────────────────────────────────────────────────────────────────────────────────┘
```
| Control | Choices / default | Does | Who |
|---------|-------------------|------|-----|
| [+ تسجيل مخالفة] | — | §2 | `discipline.violation.record` |
| «بحاجة لإجراء» chips | counts for the caller only: awaiting decision (if he is an approver), objections to answer (if decider), overdue objections, decision deadline ≤ 5 days | apply that filter | each chip hidden when not relevant to the caller |
| Filters | stage (multi), type, entity, unit, period (occurred_on, default: last 90 days), money status | filter, URL-synced | `discipline.violation.read` |
| Row | employee · type + occurrence · date · stage badge (+ countdown line) · money chip | §3 | read |
| ⋮ | «سجل الغرامات» (§6.2) · «تصدير القائمة (CSV)» (no free text) · «جدول المخالفات» (§6.1) | — | per target permission |
States: skeleton · Empty `disc.list.empty` (+ record button) · filtered empty `disc.list.filtered_empty` · Error · Denied.
Mobile 390: cards (employee, type, stage badge, countdown, money chip); action chips scroll horizontally in their
own labelled region; filters in a bottom sheet «تصفية (3)».

## 2. Record violation — dialog (today) → full page `/discipline/violations/new` **[D2]**
Steps on one page (sections), because the facts are frozen after save:
| Field | Choices / default | Rules |
|-------|-------------------|-------|
| الموظف * | employee picker (in caller's reach) | — |
| نوع المخالفة * | active types grouped by category; search | inactive types hidden |
| تاريخ المخالفة * | date ≤ today | — |
| تاريخ اكتشافها * | ≥ occurred, ≤ today; default today | > 30 days before today → blocked `disc.err.too_late_charge` (R-DP-04) |
| Preview panel (live, `POST /v1/discipline/violations/preview`) | "هذه المرة {n} لهذا النوع خلال 180 يوماً" + list of the earlier ones counted (date, penalty) · penalty from the table · money amount from daily wage · warnings | read-only |
| الجزاء | (•) حسب الجدول: {penalty} · ( ) جزاء أخف… (only if the type allows it) | lighter: pick kind/amount from options strictly lighter than the table; reason required (0–300) **[D3]** |
| محضر التحقيق * | multiline 1–4000; help `disc.notes.help` (facts, questions, answers — R-DP-03) | stays under RLS; never shown to the employee in this card **[A2]** |
| مهلة إفادة الموظف | read-only: "حتى {date} ({n} أيام) — من إعدادات الشركة" | T-0142 D3 |
| Notice | `disc.record.notice`: the employee will be notified now and can give a statement until {date}; the decision can't be approved before that unless he answers earlier | — |
Buttons: [تسجيل وإشعار الموظف] · [إلغاء]. Confirm dialog `disc.record.confirm` (facts can't be edited later; a
mistake is fixed by cancelling and recording again). After save → §3.
Errors: 409 duplicate (same employee, type, date) → `disc.err.duplicate` with link to the existing case.
Mobile: single column; preview panel collapses into a summary line «الجزاء المقترح: خصم يوم واحد (250.00 ر.س)» + [التفاصيل].

## 3. Case page — `/discipline/violations/:id`
```
┌ المخالفات › فهد (تجريبي) · التأخر عن الدوام ─────────────────────── [ إجراءات ▾ ] ┐
│ ● تسجيل ── ● إفادة ── ◉ القرار ── ○ الاعتراض ── ○ نهائي          (stepper)          │
│ المرحلة: بانتظار القرار · آخر موعد لإيقاع الجزاء: 09 يناير 2027 (متبقٍ 26 يوماً)       │
├ الوقائع ─────────────────────────┬ الجزاء والمال ─────────────────────────────────┤
│ تاريخ المخالفة: 10 ديسمبر 2026    │ الجزاء: خصم 25% من أجر يوم (المرة 2)              │
│ تاريخ الاكتشاف: 11 ديسمبر 2026    │ المبلغ: 62.50 ر.س · الأجر اليومي 250.00           │
│ المرات السابقة المحتسبة: 1 ›       │ حالة الخصم: بانتظار الخصم                        │
│ المسجِّل: سارة (تجريبي)            │ الشهر: يُخصم في أول مسير بعد الاعتماد             │
├ محضر التحقيق (للموارد البشرية فقط) [عرض] ────────────────────────────────────────┤
├ إفادة الموظف ─ قُدّمت 12 ديسمبر 9:40 ص: «…» ───────────────────────────────────────┤
├ الاعتراض ─ لا يوجد                                                                  │
├ السجل الزمني ─────────────────────────────────────────────────────────────────────┤
│ 11 ديسمبر 10:05 ص  سُجّلت المخالفة · سارة                                            │
│ 11 ديسمبر 10:05 ص  أُشعر الموظف بالمخالفة                                            │
│ 12 ديسمبر 9:40 ص   قدّم الموظف إفادته                                                 │
└────────────────────────────────────────────────────────────────────────────────────┘
```
| Control | Shown when | Does | Who |
|---------|-----------|------|-----|
| Stepper | always | 5 steps; current = stage; text labels (not colour only) | read |
| «محضر التحقيق» [عرض] | always (collapsed) | reveals notes; reveal is audited **[D4]** | `discipline.violation.record` or approver of this case |
| «المرات السابقة المحتسبة ›» | prior_count ≥ 1 | popover list of counted cases (links) | read |
| [إجراءات ▾] → «فتح طلب الاعتماد» | S2 | opens the approval request (05 §5) where the approver decides | approver |
| → «الرد على الاعتراض» | S4 | §5 dialog | `discipline.objection.decide`, not the employee, not the recorder (server 403 → explained `disc.obj.err.recorder`) |
| → «إلغاء المخالفة» | S1/S2 | confirm dialog with reason; cancels the approval request | `discipline.violation.record` (existing cancel rules, T-0136: not own) |
| → «طباعة نموذج الإشعار» | S1+ | printable notice of the charge / decision (A4, Arabic) for the registered-mail path (R-DP-06) **[A3]** | record |
| Timeline | always | events from `/v1/discipline/violations/{id}/timeline`; each with time, actor (or «النظام»), outcome; statement/objection text in expandable rows | read |
| Money panel notes | when relevant | `disc.money.capped`, `disc.money.on_hold`, `disc.money.refund` | read |
Approval inbox (05): for violation requests the decision panel shows `disc.inbox.window_open` while S1 and the
Approve button answers 409 STATEMENT_WINDOW_OPEN with that text (Reject stays available).
States: Loading (two-column skeleton) · Not found / out of reach → 404 page (no hint the case exists) · Error · Denied.
Mobile 390: stepper becomes "الخطوة 3 من 5: القرار"; sections become cards in order: stage → penalty & money → facts
→ statement → objection → timeline; [إجراءات] is a sticky bottom button opening a sheet.

## 4. Objections queue — `/discipline/objections`
Table: الموظف · المخالفة · قُدّم في · آخر موعد للرد · الحالة · ›. Default filter: «مفتوحة» (SUBMITTED), sort by
answer due ascending; toggle «المتأخرة فقط» (`overdue=true`). Chip «متأخر الرد» in danger tone + text. Row → §3
scrolled to «الاعتراض». Empty: `disc.obj.empty`. Who: `discipline.objection.decide` (also linked from Today board
alert OBJECTION_UNANSWERED). Mobile: cards with the due date first.

## 5. Answer objection dialog
```
┌ الرد على اعتراض فهد (تجريبي) ─────────────────────────────────┐
│ نص الاعتراض: «…» (قُدّم 20 ديسمبر · آخر موعد للرد 04 يناير)     │
│ القرار:                                                          │
│ ( ) قبول الاعتراض وإلغاء الجزاء                                   │
│ ( ) تخفيف الجزاء   المبلغ الجديد ⟨ ‎   ‎ ⟩ ر.س (أقل من 62.50)      │
│ ( ) رفض الاعتراض وإبقاء الجزاء                                    │
│ ⟨ أسباب القرار * (يراها الموظف) ⟩                                 │
│ ⓘ المخصوم زيادة على المبلغ الجديد يُرد في أول مسير قادم.          │
│                               [ إلغاء ]  [ اعتماد الرد ]          │
└────────────────────────────────────────────────────────────────┘
```
| Control | Rules |
|---------|-------|
| القرار | required; «تخفيف» only for money penalties (DEDUCTION/SUSPENSION) |
| المبلغ الجديد | halalas in API, SAR with 2 decimals in UI; 0 < new < penalty amount (server 400 otherwise) |
| أسباب القرار | 1–2000 chars, required for all outcomes, shown to the employee |
| [اعتماد الرد] | confirm inside the dialog («لا يمكن تغيير الرد بعد اعتماده»), POST decision; audited; employee notified (OBJECTION_DECIDED) |
Errors: 403 OWN_OBJECTION_DECISION / RECORDER_CANNOT_DECIDE → `disc.obj.err.self` / `disc.obj.err.recorder`;
409 already decided → `disc.obj.err.decided` + reload.

## 6. Rules, register, penalty sheet, settings
### 6.1 Rule table — `/discipline/table` (extends `ViolationTypesPage`)
Grouped by category; row: name · penalties 1st→4th (chips: «إنذار كتابي», «خصم 25%», «إيقاف يومين»…) · options ·
مفعّل switch · «تحتاج تحقق قانوني» badge (`needs_verification`) · [تعديل].
Edit drawer:
| Field | Choices / default | Rules |
|-------|-------------------|-------|
| الاسم ar/en | — | 1–300 |
| الفئة | work hours / organisation / behaviour / … | existing codes |
| الجزاء في المرة 1…4 | kind ▾ (إنذار كتابي، خصم نسبة من أجر يوم، إيقاف عن العمل بدون أجر (أيام)، حرمان من العلاوة، تأجيل الترقية، فصل مع المكافأة، فصل بدون مكافأة) + value | deduction ≤ 5 days' wage (500%) and suspension ≤ 5 days (R-DP-02); kinds only from Art. 66 (R-DP-01); 4th applies to every later one |
| يُسمح بجزاء أخف عند التسجيل | switch, default on **[D3]** | — |
| يكفي التحقيق الشفهي | read-only info, computed: yes only if every occurrence is a warning or a fine ≤ 1 day (R-DP-03) | shown so HR knows when a written record is mandatory |
| مفعّل | switch | off = can't be used for new records; existing cases unaffected |
| [تم التحقق القانوني] | clears `needs_verification` | `discipline.rule.manage`; audited |
Save → review dialog "يطبَّق على المخالفات الجديدة فقط". Who: `discipline.rule.manage` (others read-only).

### 6.2 Fines register — `/discipline/fines-register` (R-DP-07)
Columns: الموظف · الأجر اليومي · مبلغ الغرامة · المخالفة (type name, never notes) · تاريخ القرار · حالة الخصم.
Filters: period (default this Hijri year? no — **Gregorian calendar year** by default, toggle), entity. Totals row:
deducted total · refunded total. [تصدير CSV] (audited). Who: `discipline.violation.read` **and** `payroll.run.read`
(wages) **[D5]**. Empty: `disc.register.empty`.

### 6.3 Penalty sheet — employee profile tab «الجزاءات» (R-DP-08)
List of that employee's cases (any stage) with stage + money chips; link to §3; [طباعة صحيفة الجزاءات] (A4).
Who: `discipline.violation.read` in reach.

### 6.4 Settings section «المخالفات والجزاءات» (spec 08)
| Key | Control | Default | Note |
|-----|---------|---------|------|
| discipline.statement_window_days | number 1–30 | 5 | exists (T-0142); applies to new cases only |
| discipline.allow_lighter_penalty | switch | on | master switch over the per-type option **[D3]** |
| (read-only) مهلة الاعتراض | text «30 يوماً من الإشعار، دون العطل الرسمية (المادة 72)» | — | law, not editable |
| (read-only) مهلة الرد على الاعتراض | text «15 يوماً من تقديم الاعتراض (المادة 72)» | — | law |
| (link) العطل الرسمية › | — | — | they change the objection deadline |

---

## Employee side

## 7. My violations — `/me/violations` (extends today's page)
Each card: type name · date · stage badge in employee words (§9 `me.disc.stage.*`) · the one action he can take now,
as a button on the card («تقديم إفادتي» / «الاطلاع والإقرار» / «تقديم اعتراض») · countdown line «متبقٍ {n} أيام».
Top banner when any case needs his action: `me.disc.banner`. Empty: `me.disc.empty` (positive, short).
Mobile-first (this is the 390 px design). Who: own data (existing self-service permission set).

## 8. My violation page — `/me/violations/:id`
```
┌ مخالفاتي › التأخر عن الدوام ─────────────────────────────┐
│ الحالة: بانتظار إفادتك · متبقٍ 3 أيام (حتى 16 ديسمبر)        │
│ ما الذي سُجّل؟                                              │
│ تأخرت عن بداية الدوام يوم 10 ديسمبر 2026.                   │
│ هذه المرة الثانية لهذا النوع خلال 180 يوماً.                  │
│ الجزاء المقترح: خصم 25% من أجر يوم (62.50 ر.س)             │
│ ┌ حقك ───────────────────────────────────────────────┐     │
│ │ لك أن تقدّم إفادتك قبل اتخاذ القرار. لن يُعتمد الجزاء  │     │
│ │ قبل 16 ديسمبر إلا إذا قدّمت إفادتك قبل ذلك.            │     │
│ └─────────────────────────────────────────────────────┘     │
│ [ تقديم إفادتي ]                                             │
│ السجل الزمني ▾                                               │
└────────────────────────────────────────────────────────────┘
```
Actions by stage (each one a full-width button on mobile; one primary at a time):
| Stage | Action | Dialog / rule |
|-------|--------|---------------|
| S1 | «تقديم إفادتي» | text 1–2000 (`POST …/statement`), confirm «لا يمكن تعديل الإفادة بعد إرسالها»; after the window: action gone, text `me.disc.window_closed` |
| S3 (just decided) | «الاطلاع والإقرار» | acknowledges receipt only — copy makes clear it is **not** agreement (`me.disc.ack.help`); `POST …/acknowledge` |
| S3 | «تقديم اعتراض» | text 1–2000; confirm `me.disc.obj.confirm` (one objection only; deadline; the company answers within 15 days); `POST …/objection`; after deadline: 409 → `me.disc.obj.too_late` |
| S4 | «سحب الاعتراض» | confirm `me.disc.obj.withdraw.confirm` (can't file another); `POST …/objection/withdraw` |
| S5 after REJECTED/AMENDED | — | info box `me.disc.court` (labour court within 30 days, outside the system) |
| S6 | — | `me.disc.accepted` + refund line if money was deducted |
Investigation notes are never shown here **[A2]**. Money line: "سيُخصم من راتب {month}" / "خُصم من راتب {month}" /
"موقوف حتى الرد على اعتراضك" / "سيُرد لك {amount} في الراتب القادم".
Errors: 409 WINDOW_CLOSED / DEADLINE_PASSED → the matching message and the page reloads to the new stage.
Not his case → 404 page. Mobile: as drawn; timeline collapsed by default.

## 9. Copy (Arabic first)
| Key | Arabic | English |
|-----|--------|---------|
| disc.stage.s1 … s8 | بانتظار إفادة الموظف / بانتظار القرار / صدر القرار · مهلة الاعتراض مفتوحة / اعتراض قيد النظر / نهائي / أُلغي الجزاء بعد الاعتراض / لم يُعتمد الجزاء / ملغاة | Awaiting employee statement / Awaiting decision / Decided · objection period open / Objection under review / Final / Penalty cancelled after objection / Penalty not approved / Cancelled |
| disc.overdue | متأخر الرد | Answer overdue |
| disc.money.none / pending / scheduled / in_payroll / deducted / on_hold / refund / cancelled | لا يوجد خصم / بانتظار الخصم / مجدول لراتب {month} / في مسير قيد الاحتساب / مخصوم / موقوف بسبب الاعتراض / يُرد {amount} / ملغى | No deduction / Awaiting deduction / Scheduled for {month} pay / In a payroll being calculated / Deducted / On hold (objection) / {amount} to refund / Cancelled |
| disc.money.capped | الخصومات في شهر واحد لا تتجاوز أجر 5 أيام، فقد يُخصم الباقي في شهر لاحق. | Deductions in one month can't exceed 5 days' wage, so the rest may be deducted in a later month. |
| disc.money.on_hold | لن يُخصم هذا الجزاء حتى يُرد على الاعتراض. | This penalty won't be deducted until the objection is answered. |
| disc.money.refund | سيُرد {amount} في أول مسير قادم. | {amount} will be refunded in the next payroll. |
| disc.days_left | {n, plural, zero {ينتهي اليوم} one {متبقٍ يوم واحد} two {متبقٍ يومان} few {متبقٍ # أيام} many {متبقٍ # يوماً} other {متبقٍ # يوم}} | {n, plural, =0 {Ends today} one {# day left} other {# days left}} |
| disc.needs_action.decision / objections / overdue / decision_soon | بانتظار القرار / اعتراضات للرد / متأخرة / مهلة القرار قريبة | Awaiting decision / Objections to answer / Overdue / Decision deadline soon |
| disc.record | تسجيل مخالفة | Record a violation |
| disc.field.employee / type / occurred / discovered / notes | الموظف / نوع المخالفة / تاريخ المخالفة / تاريخ اكتشافها / محضر التحقيق | Employee / Violation type / Date of violation / Date discovered / Investigation record |
| disc.notes.help | اكتب الوقائع والأسئلة الموجّهة للموظف وأجوبته. يبقى المحضر للموارد البشرية ومتخذ القرار. | Write the facts, the questions put to the employee and the answers. The record stays with HR and the decision maker. |
| disc.preview.occurrence | هذه المرة {n} لهذا النوع خلال 180 يوماً. | This is occurrence {n} of this type within 180 days. |
| disc.penalty.table / lighter | حسب الجدول: {penalty} / جزاء أخف… | As in the table: {penalty} / A lighter penalty… |
| disc.penalty.lighter_reason | سبب التخفيف | Reason for the lighter penalty |
| disc.statement_window | مهلة إفادة الموظف: حتى {date} | Employee statement window: until {date} |
| disc.record.notice | سيصل للموظف إشعار الآن، ويمكنه تقديم إفادته حتى {date}. لا يُعتمد الجزاء قبل ذلك إلا إذا قدّم إفادته. | The employee is notified now and can give a statement until {date}. The penalty can't be approved before then unless the statement comes in. |
| disc.record.confirm | لا يمكن تعديل الوقائع بعد التسجيل. لتصحيح خطأ، ألغِ المخالفة وسجّلها من جديد. | Facts can't be edited after recording. To fix a mistake, cancel the case and record it again. |
| disc.record.submit | تسجيل وإشعار الموظف | Record and notify the employee |
| disc.err.too_late_charge | لا يجوز توجيه الاتهام في مخالفة مضى على اكتشافها أكثر من 30 يوماً (المادة 69). | A charge can't be made for a violation discovered more than 30 days ago (Art. 69). |
| disc.err.duplicate | توجد مخالفة مسجّلة لنفس الموظف ونفس النوع في التاريخ نفسه. | A case already exists for this employee, type and date. |
| disc.decision_due | آخر موعد لإيقاع الجزاء: {date} | Last date to impose the penalty: {date} |
| disc.inbox.window_open | مهلة إفادة الموظف مفتوحة حتى {date}. يمكن رفض الجزاء الآن، أما اعتماده فبعد انتهاء المهلة أو وصول الإفادة. | The employee's statement window is open until {date}. You can reject now; approval waits for the statement or the end of the window. |
| disc.notes.reveal | عرض المحضر | Show the record |
| disc.print_notice | طباعة نموذج الإشعار | Print notice form |
| disc.cancel.confirm | ستُلغى المخالفة وطلب اعتمادها، ويُشعر الموظف بالإلغاء. | The case and its approval request will be cancelled, and the employee notified. |
| disc.obj.queue | الاعتراضات | Objections |
| disc.obj.empty | لا توجد اعتراضات مفتوحة. | No open objections. |
| disc.obj.answer | الرد على الاعتراض | Answer objection |
| disc.obj.accept / amend / reject | قبول الاعتراض وإلغاء الجزاء / تخفيف الجزاء / رفض الاعتراض وإبقاء الجزاء | Accept and cancel the penalty / Reduce the penalty / Reject and keep the penalty |
| disc.obj.new_amount | المبلغ الجديد (أقل من {amount}) | New amount (less than {amount}) |
| disc.obj.reason | أسباب القرار (يراها الموظف) | Reasons (the employee sees them) |
| disc.obj.final | لا يمكن تغيير الرد بعد اعتماده. | The answer can't be changed once confirmed. |
| disc.obj.submit | اعتماد الرد | Confirm answer |
| disc.obj.err.self | لا يمكنك الرد على اعتراض يخصك. | You can't answer an objection about yourself. |
| disc.obj.err.recorder | لا يرد على الاعتراض من سجّل المخالفة. يُحال إلى مسؤول آخر. | The person who recorded the case can't answer its objection. Another officer must. |
| disc.obj.err.decided | سبق الرد على هذا الاعتراض. | This objection was already answered. |
| disc.table.lighter_allowed | يُسمح بجزاء أخف عند التسجيل | A lighter penalty is allowed when recording |
| disc.table.oral_ok | يكفي التحقيق الشفهي (المادة 71) | Oral questioning is enough (Art. 71) |
| disc.table.needs_check | تحتاج تحقق قانوني | Needs legal check |
| disc.table.verified | تم التحقق القانوني | Legally checked |
| disc.table.new_only | التعديل يطبَّق على المخالفات الجديدة فقط. | Changes apply to new cases only. |
| disc.register.title | سجل الغرامات | Fines register |
| disc.register.empty | لا توجد غرامات في هذه الفترة. | No fines in this period. |
| disc.sheet.title / print | الجزاءات / طباعة صحيفة الجزاءات | Penalties / Print penalty sheet |
| me.disc.title | مخالفاتي | My violations |
| me.disc.empty | لا توجد مخالفات مسجّلة عليك. | You have no recorded violations. |
| me.disc.banner | لديك مخالفة تحتاج إجراءً منك قبل انتهاء مهلتها. | A violation needs your action before its deadline. |
| me.disc.stage.s1 / s2 / s3 / s4 / s5 / s6 / s7 / s8 | بانتظار إفادتك / قيد القرار / صدر القرار · يمكنك الاعتراض / اعتراضك قيد النظر / نهائي / أُلغي الجزاء / لم يُعتمد الجزاء / ملغاة | Waiting for your statement / Being decided / Decided · you can object / Your objection is under review / Final / Penalty cancelled / Penalty not approved / Cancelled |
| me.disc.what | ما الذي سُجّل؟ | What was recorded? |
| me.disc.rights | حقك | Your rights |
| me.disc.rights.s1 | لك أن تقدّم إفادتك قبل اتخاذ القرار. لن يُعتمد الجزاء قبل {date} إلا إذا قدّمت إفادتك قبل ذلك. | You may give your statement before a decision. The penalty won't be approved before {date} unless you send it earlier. |
| me.disc.rights.s3 | يمكنك تقديم اعتراض مكتوب واحد حتى {date} (لا تُحتسب العطل الرسمية). ترد الشركة خلال 15 يوماً. | You can file one written objection until {date} (public holidays not counted). The company answers within 15 days. |
| me.disc.statement | تقديم إفادتي | Give my statement |
| me.disc.statement.confirm | لا يمكن تعديل الإفادة بعد إرسالها. | The statement can't be edited after sending. |
| me.disc.window_closed | انتهت مهلة الإفادة في {date}. | The statement window ended on {date}. |
| me.disc.ack | الاطلاع والإقرار | Acknowledge receipt |
| me.disc.ack.help | الإقرار يعني أنك اطّلعت على القرار فقط، ولا يعني موافقتك عليه، ولا يمنعك من الاعتراض. | Acknowledging means you have seen the decision only. It is not agreement and doesn't stop you from objecting. |
| me.disc.object | تقديم اعتراض | File an objection |
| me.disc.obj.confirm | يُقبل اعتراض واحد فقط لكل مخالفة. بعد الإرسال لا يمكن تعديله، ويمكنك سحبه قبل الرد. | Only one objection per case. After sending it can't be edited; you can withdraw it before it is answered. |
| me.disc.obj.too_late | انتهت مهلة الاعتراض في {date}. | The objection period ended on {date}. |
| me.disc.obj.withdraw | سحب الاعتراض | Withdraw objection |
| me.disc.obj.withdraw.confirm | إذا سحبت الاعتراض لا يمكنك تقديم اعتراض آخر على هذه المخالفة. | If you withdraw, you can't file another objection on this case. |
| me.disc.court | إذا لم يناسبك الرد، يحق لك الاعتراض أمام المحكمة العمالية خلال 30 يوماً من تاريخ الرد (لا تُحتسب العطل الرسمية). | If the answer doesn't satisfy you, you may object before the labour court within 30 days of it (public holidays not counted). |
| me.disc.accepted | قُبل اعتراضك وأُلغي الجزاء. | Your objection was accepted and the penalty cancelled. |
| me.disc.money.will / did / held / refund | سيُخصم من راتب {month} / خُصم من راتب {month} / موقوف حتى الرد على اعتراضك / سيُرد لك {amount} في الراتب القادم | Will be deducted from {month} pay / Deducted from {month} pay / On hold until your objection is answered / {amount} will be refunded in your next pay |
| notif.violation_recorded / decided / objection_decided / objection_unanswered | سُجّلت عليك مخالفة. يمكنك تقديم إفادتك. / صدر قرار في مخالفة تخصك. / صدر الرد على اعتراضك. / اعتراض لم يُرد عليه في موعده. | A violation was recorded. You can give your statement. / A decision was made on your case. / Your objection was answered. / An objection was not answered on time. |
Notifications carry no names, amounts or text (T-0142); the copy above is all they show.

## 10. Data, API and permissions
### 10.1 Exists (main) + in build (T-0142 contract)
main: `GET/POST /v1/discipline/violations`, `POST …/preview`, `GET …/{id}`, `GET/POST /v1/discipline/violation-types`,
`PUT …/{code}`, `GET /v1/me/violations`; permissions `discipline.violation.read/record`, `discipline.rule.manage`.
T-0142: `GET/POST /v1/me/violations/{id}{,/statement,/acknowledge,/objection,/objection/withdraw,/timeline}`,
`GET /v1/discipline/objections{,/{id}}`, `POST …/{id}/decision`, `GET /v1/discipline/violations/{id}/timeline`;
fields `statement_due_on`, `statement_submitted_at`, `acknowledged_at`, `objection_*`, `effective_amount`,
`answer_due_on`, `overdue`, `refund_due`, `refunded_amount`; permission `discipline.objection.decide`; setting
`discipline.statement_window_days`; notification kinds VIOLATION_RECORDED, OBJECTION_*.

### 10.2 Missing — ask claude-backend (follow-up to T-0142, small)
| Change | Detail |
|--------|--------|
| `decision_due_on` | derived on violation + list: later of `statement_submitted_at::date` / `statement_due_on` + 30 days (R-DP-04) **[A1]**; APPROVE after it → 409 `DECISION_TOO_LATE` (legal block) — confirm with claude-research |
| Charge time limit | POST violations: `discovered_on` < today − 30 → 400 `discovered_on` TOO_LATE (if T-0128 has not done it) |
| Lighter penalty | POST violations body `penalty_override {kind, deduction_bp?, suspension_days?, reason}`; server: allowed only if type `allows_lighter` and company `discipline.allow_lighter_penalty`; strictly lighter by a fixed severity order (warning < deduction by bp < suspension by days < withhold raise < defer promotion < dismissal with award < without); 400 `penalty_override` HEAVIER_OR_EQUAL / NOT_ALLOWED; frozen like the rest of the facts |
| Type option | `discipline_violation_types.allows_lighter boolean NOT NULL DEFAULT true`; `oral_investigation_ok` computed in the API response |
| List filters + derived fields | `GET /v1/discipline/violations?stage=&needs_action=&money_status=&legal_entity_id=&org_unit_id=` and each item carries `stage` (S1–S8 codes) and `money_status` so web and API agree |
| Needs-action counts | `GET /v1/discipline/summary` → `{awaiting_decision_mine, objections_open, objections_overdue, decision_due_soon}` for the caller |
| Fines register | `GET /v1/discipline/fines-register?from&to&legal_entity_id` + `/export` (CSV, audited); needs `discipline.violation.read` + `payroll.run.read` **[D5]** |
| Notes reveal audit | `GET /v1/discipline/violations/{id}` returns notes only with `?include=notes`, which writes an audit event `discipline.notes.view` **[D4]** |
| Setting | `discipline.allow_lighter_penalty` (boolean, default true, group DISCIPLINE) |
| Attachments | **not in this card**: no employee upload path until T-0111 (file storage) — T-0142 D9 **[D6]** |
Permission labels for spec 06 §8.3: `discipline.objection.decide` = «الرد على اعتراضات المخالفات» (scoped, ⚠).

## 11. Decisions for claude-orch to check
| # | Decision | Why |
|---|----------|-----|
| D1 | One derived "stage" (S1–S8) computed by the API, shown everywhere | One vocabulary for employee, HR and payroll; avoids a misleading "expired" state |
| D2 | Recording moves from a dialog to a full page | Facts are frozen after save; the preview and legal checks need room |
| D3 | A lighter penalty may be chosen at recording (never heavier), with reason; per-type and company switches | The law allows the regulation's penalty or less; never more (R-DP-01) |
| D4 | Investigation notes are hidden by default and revealing them is audited; never shown to the employee in this card | Notes hold sensitive statements; employee access to the record is a legal question → claude-research **[A2]** |
| D5 | Fines register needs violation read **and** payroll read | It shows daily wages |
| D6 | No attachments in wave 1 (text only) | No safe upload path before T-0111 |
| D7 | Objection and answer deadlines are shown as law (read-only), not company settings | R-DP-06 fixes them |

## 12. Acceptance checks
1. Employee sees «بانتظار إفادتك» with the correct days left; submits a statement; HR case shows it in the timeline.
2. Approver presses Approve during the window with no statement → message `disc.inbox.window_open`; Reject works.
3. Recording a case discovered 31 days ago is blocked with the Art. 69 message; 30 days is allowed.
4. Decided case: employee acknowledges (copy says it isn't agreement), files one objection on the last allowed day
   (holidays skipped per the company holiday list), cannot file a second; day after deadline → `me.disc.obj.too_late`.
5. HR decider who recorded the case cannot answer (recorder message); another decider amends 62.50 → 25.00; employee
   sees the reasons and «سيُرد لك 37.50 في الراتب القادم» if it was already deducted.
6. Objection open past 15 days shows «متأخر الرد» in the queue and the Today alert; never auto-decided.
7. Lighter penalty: allowed lighter saves with reason; equal/heavier → 400; type with option off hides the choice.
8. Fines register totals equal the sum of deducted minus refunded money penalties for the period; hidden without
   `payroll.run.read`.
9. Notes reveal writes one audit event; employee API never returns notes.
10. All employee screens work at 390 px with one primary action at a time; Arabic and English; dates Hijri · Gregorian;
    amounts with 2 decimals and «ر.س» isolated; screen reader reads stage and countdown.
