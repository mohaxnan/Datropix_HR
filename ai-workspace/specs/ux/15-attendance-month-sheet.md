# 15 — Monthly attendance sheet, confirmed before payroll

> Card T-0149 · Status: DRAFT v1.0, **spec only** (claude-ux, 2026-12-15) · Conventions, states, terms, accessibility
> baseline: README.md · Inventory read on `dad22892` plus branch `task/T-0169-sick-pay-in-payroll` (`979488fd`); code
> reading, nothing was run. Names and numbers are invented. **[D#]** = decision (§17). «verify» = verify at the official
> source before the copy or the rule ships (§16).

## 0. The result in the Owner's words (ملخص لصاحب المشروع)
1. آخر الشهر تفتح صفحة واحدة: «كشف الحضور الشهري». فوقها ما يحتاج قرارك فقط، بالاسم واليوم.
2. كل سطر له زر واحد واضح: أكمل الوقت، أكّد الغياب، اقبل الساعات الإضافية. ويمكن إنهاء أسطر كثيرة بضغطة واحدة.
3. تضغط «تأكيد الكشف»، فتُحفظ الأرقام باسمك ووقتك، ويأخذ مسير الرواتب هذه الأرقام نفسها.
4. إذا تغيّر يوم بعد التأكيد، لا يتغير الراتب في الخفاء: يظهر «فرق» باسم الموظف، وتقرر أنت دخوله في الراتب القادم.
5. الشركة لا تحسم عن الخروج المبكر ولا نقص الساعات ولا البصمة الناقصة ما دامت لم تختر ذلك من الإعدادات.

**Out of scope:** overtime and short-absence requests (slice 2); devices and mobile punch (slice 3); time off in place of
overtime pay; a full-day deduction for a missed punch (§8); rules by employee group; paying a difference inside an
end-of-service settlement (§7 gives a manual way out); money amounts on the sheet (it shows days and minutes only).

## 1. What exists and what is missing
### 1.1 Exists
| Need | Today |
|------|-------|
| A judged day | `attendance/src/compute.rs`: status, in, out, late, early leave, short minutes, missing punch, overtime (accepted by the pattern / waiting), above the daily cap. Computed on read, up to yesterday; **nothing is stored** |
| Month totals | `GET /v1/time/attendance/summary?month=` (paged by employee, no legal entity filter) → screen `/time/summary` with CSV |
| One employee's days | `GET /v1/time/employees/{id}/attendance?from&to` → calendar `/time/attendance?employee=&month=` |
| Enter a missing punch | `POST /v1/time/punches` (`time.punch.manage`): immediate, audited, no reason field; a punch is never deleted |
| Correct a day | `POST /v1/time/corrections` → approval manager → HR admin; applied by a job after the decision |
| Schedule of past days | roster with `time.roster.change_past`; 409 `PAYROLL_LOCKED` when the run is LOCKED |
| Leave for someone else | `POST /v1/leave/requests` with `leave.request.submit_on_behalf` |
| Excel by period | `GET /v1/reports/attendance/xlsx` (legal entity, department) |
| Late deduction | settings `payroll.late_deduction` (NONE by default / MINUTE_RATE), `payroll.late_allowance_minutes` |
| "Only the excess past the grace" | **already built per work pattern** (`late_counts_from` = AFTER_GRACE). No new company key is needed |
| What payroll reads | `payroll/src/runs.rs` recomputes attendance **live** at each calculation: ABSENCE by day, LATE by setting. Overtime only from entries typed into the run |
| Warning | T-0169: `ATTENDANCE_NOT_PRICED` (early leave, short hours, missing punch) on the payslip and the run |
### 1.2 Missing (gaps)
| # | Gap | Part |
|---|-----|------|
| G1 | The sheet itself: status, stored confirmed days, totals, decisions, exclusions, differences, history | 1, 2a, 2b |
| G2 | Exceptions as a list over all employees; today it needs one call per employee | 2a |
| G3 | Overtime and short minutes in `AttendanceTotals` and on any screen | 2a |
| G4 | Overtime decision; accepted minutes to payroll. Also the minutes a pattern already accepts never reach payroll today | 2a, 3 |
| G5 | Payroll reads the confirmed sheet; refusal to send a run without it or after it changed | 3 |
| G6 | A change of a closed day leaves a visible difference. Today a correction or punch in a LOCKED month is accepted and has no effect and no notice | 2b, 3 |
| G7 | Settings of §8 (three deduction keys, source of attendance, closing day, open exceptions, late rounding) | 2a, 3 |
| G8 | Manager's opinion and "my team is reviewed" | 2a |
| G9 | PDF and Excel of the sheet with decisions | 2b |
| G10 | Employee's month status (`/v1/me/…`), three notices | 2b |
| G11 | Pending leave visible to attendance (the calendar port gives approved leave only) | 2a |
| G12 | Optional note on `POST /v1/time/punches` | 2a |

## 2. Entry points, address, who sees it
Page `/time/sheet?entity={id}&month=YYYY-MM`. One sheet per legal entity and month, the same key as a payroll run.
| From | Link |
|------|------|
| Menu «الحضور» | «كشف الحضور الشهري» **replaces** «ملخص الحضور الشهري»; `/time/summary?month=` redirects here **[D1]** |
| Home, from the 1st of the next month | «كشف حضور {month} لم يُؤكد بعد» (`time.sheet.confirm`) |
| Payroll run page | the block of §9 |
| Daily board, punches page | «كشف هذا الشهر» |
| Notice to the manager | his team's rows of that sheet |
Entity: preselected when the caller reaches only one; otherwise the last one used. Month: default last month until its
sheet is confirmed, then this month. No month after the current one.

| Permission | Allows | Default roles |
|------------|--------|---------------|
| `time.attendance.read` (exists) | open the sheet for the people in reach | HR admin, HR officer, manager (team) |
| `time.sheet.review` (new) | give an opinion, mark the team reviewed | manager |
| `time.sheet.manage` (new) | decide, exclude, decide differences, export | HR admin, HR officer |
| `time.sheet.confirm` (new) | confirm and reopen; must reach every employee of the sheet | HR admin |
An employee whose only reach is himself is sent to his own record (§11), not to this page.
**No one decides his own rows**, and the server refuses it (`OWN_RECORD`): the row says who can. The account owner may,
and the history then shows «قرار مالك الحساب على سجله».

## 3. Statuses and who moves them
| Sheet status | Badge | Meaning | Moved by |
|--------------|-------|---------|----------|
| OPEN | مفتوح (adds «الشهر جارٍ» or «أُعيد فتحه») | days are computed live; decisions are possible | system, or reopening |
| CONFIRMED | مؤكد | numbers stored with a version, a name and a time; they never change | `time.sheet.confirm` |
| CONFIRMED + run sent, approved or locked | مؤكد · دخل الرواتب | cannot be reopened | the pay run |

| Employee on the sheet | Badge | When |
|-----------------------|-------|------|
| NEEDS_DECISION | يحتاج قرارًا ({n}) | at least one open item of group A (§5) |
| CLEAR | جاهز | nothing open |
| EXCLUDED | خارج الكشف | HR left him out, with a reason (§6.3) |
Only his own employment days count when he joined or left inside the month; the row says «من {date}» or «حتى {date}».

## 4. The page
```
┌ كشف الحضور الشهري ───────────────────────────── [ طباعة ] [ Excel ] [ ⋮ ] ┐
│ ‹ الشهر السابق   نوفمبر 2026   الشهر التالي ›     الكيان ⟨شركة تجريبية ▾⟩    │
│ (مفتوح)  42 موظفًا · محسوب حتى 30 نوفمبر 2026                                │
│ ① معالجة الاستثناءات ─── ② تأكيد الكشف ─── ③ حساب الرواتب                  │
├ يحتاج قرارك (18) ──────────────────────────────────────────────────────────┤
│ [الكل 18] [غياب 5] [بصمة ناقصة 4] [إضافي 6] [تصحيح ينتظر 2] [فروقات 1]        │
│ ⟨ 🔍 الاسم أو الرقم ⟩   الإدارة ▾   رأي المدير ▾                               │
│ ☐ سارة (تجريبي) ‎E-014‎    الأحد 8 نوفمبر   غياب بلا إجازة                     │
│      رأي المدير: لم يحضر              [ تأكيد الغياب ]   خيارات أخرى ▾          │
│ ☐ خالد (تجريبي) ‎E-021‎    الاثنين 9 نوفمبر  بصمة ناقصة · دخول 08:02            │
│                                       [ إكمال الوقت ]    خيارات أخرى ▾          │
│ ☐ ماجد (تجريبي) ‎E-030‎    الخميس 12 نوفمبر  عمل إضافي ساعتان                   │
│      رأي المدير: كُلّف بالعمل           [ قبول الساعات ]   خيارات أخرى ▾          │
├ محسوب حسب سياسة الشركة (23) ▸ ───────────────────────────────────────────────┤
├ كل الموظفين (42) ▸ ─────────────────────────────────────────────────────────┤
└ 18 سطرًا يحتاج قرارًا                                  [ تأكيد الكشف ] ───────┘
```
- The first section is open by default; the other two are closed with their counts. When nothing is left:
  `open.none` and the confirm button becomes the primary one.
- **All employees** table: employee · scheduled days · present · absent · leave · late · early leave · short hours ·
  accepted overtime · state. A row opens the person's month **in a side panel** (same calendar as `/time/attendance`),
  with each decision on its day, so HR never loses his place in the list.
- Sort: oldest day first inside a type; «حسب الموظف» groups all items of one person.
- After a decision the row leaves the list, the count drops, focus moves to the next row, and a message with
  [تراجع] stays until the next action (no time limit).
- Data older than the last change: «تغيّرت بيانات الكشف» [تحديث]; never reorders rows under the pointer.
- **Suspicious day:** when more than half of the scheduled people have no punch on one date, a notice stands above the
  list: «أكثر من نصف الموظفين بلا بصمات يوم {date}. قد يكون الجهاز متوقفًا.» [استيراد البصمات] [اعتبارهم حاضرين]. The
  bulk action "confirm absence" for that date asks a second time.
- **No punch at all in the month:** see §6.4.

## 5. Exceptions and the one action for each
**Group A — needs a decision.** "Must" = the sheet cannot be confirmed while one is open, because either answer moves
money and no company policy answers it **[D2]**. The rest follow the setting warn / stop (§8, default warn).
| Type | When (source) | Main action | Other choices | Must |
|------|---------------|-------------|---------------|------|
| غياب بلا إجازة | ABSENT. If punches exist but were outside the allowed time, the row says «بصمة خارج الوقت المسموح: 10:40» | **تأكيد الغياب**: day not paid | إكمال الوقت · تسجيل إجازة له · غياب بعذر بلا حسم (reason) | yes |
| بصمة ناقصة | PRESENT, only in or only out | **إكمال الوقت**: the missing time, reason; saved as a manual punch, the day is judged again | اعتماد اليوم كما هو (present, nothing deducted) | no |
| عمل إضافي | waiting minutes > 0; minutes the pattern accepts by itself arrive as «مقبول حسب نمط الدوام» and can be refused | **قبول الساعات** | قبول جزء (minutes ≤ computed) · رفض (reason) | yes |
| تصحيح ينتظر | PENDING correction on a day of the month | **فتح الطلب** (decides it where he may) | — | no |
| إجازة تنتظر الاعتماد | a pending leave covers an absent day | **فتح الطلب** | تأكيد الغياب | yes (it is an absence) |
| بلا نمط دوام | no pattern applies (not exempt, not a rest day) | **تحديد الدوام** → roster on that date | اليوم ليس يوم عمل (reason) | no |
| فرق من شهر سابق | §7 | **إضافة إلى راتب {month}** | عدم الاحتساب (reason) · سُوّي خارج الرواتب (reason) | yes |

**Group B — already settled by company policy.** Late, early leave and short hours need no click; the column «الأثر»
says what will happen: «لا يُحسم» or «يُحسم 35 دقيقة». One action: **إعفاء هذا اليوم** (reason) **[D3]**.
Rules that keep a minute from being counted twice:
- an absent day has nothing but the absence; a missed period counts as short hours, never also as early leave;
- a day with a missing punch shows **only** the missing punch (and lateness). Today an hours-only pattern also counts its
  whole required time as short (§15 F5); it must wait until the time is completed;
- an hours-per-week pattern is judged in the month in which its week **ends**, so a week across two months is never lost.

Overtime row shows: day type (normal / rest day / holiday), computed minutes, the manager's answer, the person's accepted
hours this year, and a warning near the yearly limit or above the daily cap «verify». Refusing hours that were worked is
sensitive: the dialog says `ot.refuse.note`.

A decision keeps the facts it was made on (in, out, minutes). If the day changes later, the decision is void and the row
returns with «تغيّر اليوم بعد قرارك السابق».

## 6. Actions
### 6.1 Dialogs (all: title names the person and the day; Enter saves; values kept on failure)
| Dialog | Fields |
|--------|--------|
| إكمال الوقت | the known time read-only · الوقت الناقص * (time, «اليوم التالي» shown when it crosses midnight) · السبب * 3–300 |
| غياب بعذر بلا حسم · إعفاء · رفض الإضافي · اليوم ليس يوم عمل | السبب * 3–300, hint «يظهر للموظف في سجله» |
| قبول جزء من الإضافي | الدقائق المقبولة * (1 … computed) · السبب * |
| تسجيل إجازة له | existing leave request form, employee and date filled |
### 6.2 Bulk
Tick rows **of one type** (checkbox in the header = all shown; then «تحديد كل الـ{n}»). Bar at the bottom:
«حُدد 12» + the actions valid for that type: confirm absence · treat missing punch as it is · accept overtime · refuse
overtime (one reason) · waive. Never in bulk: completing a time, leave, part of overtime.
Always a summary before saving: «ستؤكد غياب 12 يومًا لـ 9 موظفين. لن تُدفع أجور هذه الأيام.» At most 200 rows a call.
The result is per row: «حُفظ 11، ولم يُحفظ 1» with the reason and the row still ticked.
### 6.3 Leave one employee out
Person panel → ⋮ «إبقاؤه خارج الكشف» (reason). His days do not close, and payroll pays him his month **with no effect from
attendance**, with a warning on his payslip. The dialog says so. Once settled, the result is a difference (§7). Undo is
possible while the sheet is open **[D4]**.
### 6.4 Confirm
Button state: never disabled without words. If it cannot run, it opens the list of reasons with links.
```
┌ تأكيد كشف حضور نوفمبر 2026 ───────────────────────────┐
│ شركة تجريبية · 42 موظفًا · 1 خارج الكشف                  │
│ غياب يُحسم: 4 أيام (3 موظفين)                            │
│ تأخير: 310 دقيقة، لا يُحسم حسب سياسة الشركة               │
│ عمل إضافي مقبول: 9 ساعات (5 موظفين) · مرفوض: ساعتان        │
│ ⚠ بصمات ناقصة لم تُعالج: 2. تُحسب أيام حضور ولا يُحسم عنها.  │
│ بعد التأكيد لا تتغير هذه الأرقام إلا بإعادة فتح لها سبب.     │
│ [ تأكيد الكشف ]   [ رجوع للكشف ]                          │
└──────────────────────────────────────────────────────┘
```
Refused when: the month (or closing day, §8) is not over · a "must" item is open · open exceptions and the company chose
"stop" · the caller does not reach everyone · the numbers changed since the page was read (`SHEET_CHANGED`: reload, show
what changed, ask again) · already confirmed (`ALREADY_CONFIRMED`: name and time of the one who did it).
**No punch at all in the month:** the sheet does not offer "confirm absence" for everyone. It shows `nopunch.title` with
[استيراد البصمات] and «تأكيد بلا أثر على الرواتب» (reason) **[D5]**.
### 6.5 Reopen
⋮ «إعادة فتح الكشف» · السبب * 10–300. Decisions stay; the confirmed version stays in the history.
| Pay run of that month | Reopen | Then |
|-----------------------|--------|------|
| none, or DRAFT | yes | nothing else |
| CALCULATED | yes; dialog says the run must be calculated again | the run shows §9 "changed" and cannot be sent |
| REVIEWED (with the approver) | no | «المسير عند المعتمِد. إن أُعيد أو رُفض أمكن إعادة الفتح.» + link to the request |
| APPROVED, LOCKED | no | «صدر راتب هذا الشهر. أي تغيير يظهر فرقًا في كشف الشهر التالي.» |

## 7. After confirmation: differences, never silence **[D6]**
1. **A fact about a closed day is accepted** (late device file, manual punch, approved correction, leave approved late,
   holiday added): the confirmed numbers stay, and the day becomes a **difference**: person, day, was → is, effect.
2. **A change of the rule is refused** on closed days (schedule, special case, pattern): `SHEET_CONFIRMED`, with the way
   to reopen. Otherwise past days would be judged by a new rule.
3. While the run is not yet sent, the confirmed sheet shows «وصل تغيير بعد التأكيد (2)» with two ways: reopen, so that it
   enters this salary, or leave it for next month.
4. Otherwise it waits in group A of the next open sheet of that entity, under «فروقات من أشهر سابقة»:
```
│ سارة (تجريبي)   الأحد 8 نوفمبر   كان: غياب   أصبح: حاضر (08:00–17:00)        │
│ الأثر: يعود لها أجر يوم   [ إضافة إلى راتب ديسمبر 2026 ]   خيارات أخرى ▾        │
```
5. Payroll prices it: the original month is calculated twice with the same contract and the policy saved with that sheet,
   once as confirmed and once as corrected. The gap of the attendance lines is one payslip line «فرق حضور نوفمبر 2026».
   Social insurance is not touched.
6. Each difference is settled once. A later change of the same day makes a new one against the last settled value.
7. Against the employee (money to take back): never selected in bulk, the dialog says `diff.against`, and it obeys the
   half-wage limit like every deduction. It is taken only when the date of his written consent to exactly this amount is recorded in
   the run, and only whole; until then it waits and stays on every payslip (T-0229) **[D7]**.
   HR may choose another open month than the earliest (T-0231). Until a locked salary has it, every month check and the list of
   open differences name it: a month that never gets a run hides nothing.
8. The employee left meanwhile: no next salary. The row offers only «سُوّي خارج الرواتب» with a reason.

## 8. Settings (section «الحضور» and «الرواتب» of the settings hub, spec 08)
| Key (new unless †) | Label | Values · **default** | Basis shown beside it |
|--------------------|-------|----------------------|-----------------------|
| `payroll.attendance_source` | من أين يأخذ المسير أرقام الحضور؟ | **CONFIRMED_SHEET** الكشف المؤكد فقط · LIVE الحضور وقت الحساب (as today) · NONE الحضور لا يؤثر على الراتب | — |
| `payroll.late_deduction` † | حسم التأخير | **NONE** · MINUTE_RATE | R-DD-05 «verify» |
| `payroll.early_leave_deduction` | حسم الخروج المبكر | **UNSET** لم تُحدد · NONE بلا حسم · MINUTE_RATE أجر الدقائق | R-DD-05, R-DD-06 «verify» |
| `payroll.short_hours_deduction` | حسم نقص الساعات | **UNSET** · NONE · MINUTE_RATE | R-DD-05, R-DD-06 «verify» |
| `payroll.missing_punch_deduction` | حسم البصمة الناقصة | **UNSET** · NONE. No deducting value until an official source allows one **[D8]** | no source found «verify» |
| `time.sheet_open_exceptions` | عند بقاء استثناءات دون قرار | **WARN** تنبيه · STOP منع التأكيد | — |
| `time.sheet_close_day` | يوم إقفال الكشف | **MONTH_END** آخر الشهر · 20–28 | Owner decision O1 |
| `time.late_rounding_minutes` (T-0157) | تقريب دقائق التأخير إلى الأقل | **0** · 5 · 10 · 15, per day, only downwards | — |
| `payroll.attendance_difference_recovery` | هل يُسترد فرق الحضور من راتب لاحق؟ | **ONE_BY_ONE** نعم، بقرار لكل فرق على حدة · OFF لا، الفرق على الموظف لا يُحسم | Owner decision O2 |
- **UNSET deducts nothing** and is not the same as NONE: while one of the three is UNSET the sheet shows one line
  `policy.unset` to whoever may change it, and payroll keeps its warning. Choosing NONE ends the warning.
- Choosing a deducting value opens a confirmation: «سيُحسم أجر الدقائق ابتداءً من كشف {month}. لا تتغير الكشوف المؤكدة.»
  with the line `policy.legal`. It applies to open sheets only; each confirmed sheet keeps the policy it was confirmed with.
- Minutes of one day never cost more than that day's wage.
- **Closing day before month end:** the sheet can be confirmed from the day after it. Later days of the month are paid
  in full in this salary; they are judged in the next sheet as differences («أيام بعد الإقفال»).

## 9. Payroll side
Block on the run page, under the steps:
| State | Text and action |
|-------|-----------------|
| sheet open | ⚠ `run.sheetOpen` [افتح الكشف]. Calculating is allowed, with live numbers marked «أرقام حضور غير مؤكدة». **Sending for approval is refused** (`ATTENDANCE_NOT_CONFIRMED`) |
| confirmed, used | ✓ `run.sheetOk` with name, date, version [افتح الكشف] |
| confirmed or reopened after the calculation | ⚠ `run.sheetChanged` [إعادة الحساب]; sending **and locking** are refused (`ATTENDANCE_CHANGED`), as for loans and penalties |
| source LIVE | `run.live`; everything as today |
| source NONE | `run.none`; no absence, no lateness, no overtime from attendance |
- Accepted overtime is **read from the sheet** by the calculation; it is not copied into the typed entries, which people
  can delete. In the tab «الإضافات والحسميات» it is a read-only line «من كشف الحضور» **[D9]**.
- A typed overtime entry for someone whose sheet holds accepted hours: warning before saving and on the payslip
  (`OVERTIME_TWICE`). Both are paid if HR insists; nothing is removed silently.
- Payslip: ABSENCE, LATE, OVERTIME as today; new lines «خروج مبكر», «نقص ساعات» (only with a chosen policy) and
  «فرق حضور {month}». `ATTENDANCE_NOT_PRICED` (T-0169) stays for UNSET and for source LIVE, gains the waiting overtime
  minutes, and links to the sheet. Payslips already locked never change.

## 10. The manager's part
Same page, his team only, no confirm button, no settings. Title line: «تراجع فريقك فقط. القرار النهائي للموارد البشرية.»
- Absence: [لم يحضر] / [كان يعمل أو له عذر]. Overtime: [كُلّف بالعمل] / [لم يُكلَّف]. Optional note 0–300. He can change
  his answer while the sheet is open. His answer on overtime is kept as evidence of the assignment (R-OT-06 «verify»).
- Corrections waiting for him: [فتح الطلب] → his approval inbox.
- Button «أنهيت مراجعة فريقي»: HR sees «راجع المدير: 3 من 5 فرق» with the names still missing and [تذكير].
- It never blocks HR **[D10]**. HR filters by «رأي المدير: لم يحضر», ticks all and confirms in one go.

## 11. The employee's view
On `/time/attendance` (menu «سجلي»), above the calendar:
| Month | Text |
|-------|------|
| open | `me.open` + his own days that need something: «بصمة ناقصة يوم 9 نوفمبر» [طلب تصحيح] |
| confirmed | `me.confirmed` + totals as confirmed, and on each decided day the result and the reason («غياب بعذر بلا حسم», «إضافي مقبول: 90 دقيقة») |
| confirmed, he asks for a correction | allowed; the dialog says `me.late` before sending |
He never sees a manager's opinion, another person, or the policy of others. Notices (no minutes, no amounts, no reason in
the text): month ended with open days · sheet confirmed · a difference of yours was added to a salary.

## 12. Print and Excel
- **PDF** (server, Typst like the payslip; A4 landscape, header on each page, «صفحة 2 من 5»): company, entity, month
  (Gregorian only for now, decision of claude-orch 2026-12-16), status, confirmed by / at, version; one row per employee; then the decisions with their reasons;
  signature lines «أعدّه / راجعه / أكّده». An open sheet prints «مسودة غير مؤكدة» on every page, in words.
- **Excel** (server, right-to-left, text never read as a formula): «الموظفون» · «القرارات» (person, day, type, decision,
  minutes, reason, who, when) · «الفروقات». Same filters as the screen; the file states them.
- Both contain only the people in reach; every export is in the audit log.

## 13. States, phone, accessibility
| State | What is shown |
|-------|---------------|
| Loading | skeleton of header, chips and five rows; counts only when known |
| Empty: no employee in the month | `empty.people` + link to the employees |
| Empty: filter finds nothing | `empty.filter` + [مسح التصفية] |
| Nothing to decide | `open.none` + primary [تأكيد الكشف] |
| Month running | readable, decisions possible on past days, confirm explains the date |
| Error | README pattern; a failure of one section does not hide the others |
| Denied | README pattern, no counts. Sheet readable but no right to decide: rows without buttons + `denied.decide` |
| Saved by someone else | the row says «قُرر قبل قليل» with the name; nothing is overwritten |
**Phone (390 and 320 px):** rows become cards (name, day, type, main button full width, «خيارات أخرى»); the type chips
scroll in their own labelled region; the footer holds the count and [تأكيد الكشف] and never covers the focused card; the
person's month opens as a page, as a list of days instead of a grid; bulk through «تحديد». Print and Excel stay in ⋮.
**Accessibility:** type = icon + word, never colour alone; button names include the person and day («تأكيد الغياب، سارة،
الأحد 8 نوفمبر»); counts announced once per action (`role="status"`); chips are buttons with `aria-pressed`; targets
44 px on touch; times, codes and «+/−» isolated left-to-right; the stepper is an ordered list with «الخطوة الحالية».

## 14. Copy (Arabic first)
| Key | Arabic | English |
|-----|--------|---------|
| title | كشف الحضور الشهري | Monthly attendance sheet |
| status.open / running / reopened | مفتوح / مفتوح · الشهر جارٍ / مفتوح · أُعيد فتحه | Open / Open · month in progress / Open · reopened |
| status.confirmed / inPayroll | مؤكد / مؤكد · دخل الرواتب | Confirmed / Confirmed · used in payroll |
| group.decide | يحتاج قرارك | Needs your decision |
| group.policy | محسوب حسب سياسة الشركة | Settled by company policy |
| group.people | كل الموظفين | All employees |
| open.none | لا يوجد ما يحتاج قرارك. يمكنك تأكيد الكشف. | Nothing needs your decision. You can confirm the sheet. |
| type.absent / punch / overtime | غياب بلا إجازة / بصمة ناقصة / عمل إضافي | Absence without leave / Missing punch / Overtime |
| type.correction / leave / pattern / diff | تصحيح ينتظر / إجازة تنتظر الاعتماد / بلا نمط دوام / فرق من شهر سابق | Correction waiting / Leave waiting for approval / No work pattern / Difference from an earlier month |
| type.late / early / short | تأخير / خروج مبكر / نقص ساعات | Late / Early leave / Short hours |
| act.absent | تأكيد الغياب | Confirm absence |
| act.complete | إكمال الوقت | Add the missing time |
| act.asIs | اعتماد اليوم كما هو | Keep the day as it is |
| act.excused | غياب بعذر بلا حسم | Excused, no deduction |
| act.leave | تسجيل إجازة له | Record leave for this person |
| act.ot.accept / part / refuse | قبول الساعات / قبول جزء / رفض الساعات | Accept the hours / Accept part / Refuse the hours |
| act.waive | إعفاء هذا اليوم | Waive this day |
| act.other / undo | خيارات أخرى / تراجع | Other options / Undo |
| act.exclude | إبقاؤه خارج الكشف | Leave out of the sheet |
| reason.hint | يظهر السبب للموظف في سجله. | The employee sees this reason in their record. |
| effect.none / minutes | لا يُحسم / يُحسم: {minutes} | Not deducted / Deducted: {minutes} |
| decide.count | {n, plural, zero {لا أسطر تحتاج قرارًا} one {سطر واحد يحتاج قرارًا} two {سطران يحتاجان قرارًا} few {# أسطر تحتاج قرارًا} many {# سطرًا يحتاج قرارًا} other {# سطر يحتاج قرارًا}} | {n, plural, =0 {No rows need a decision} one {# row needs a decision} other {# rows need a decision}} |
| own.row | هذا سجلك. يقرر فيه زميل لديه الصلاحية أو مالك الحساب. | This is your own record. A colleague with access or the account owner decides it. |
| changed.day | تغيّر اليوم بعد القرار السابق. راجعه مرة أخرى. | This day changed after the earlier decision. Please review it again. |
| ot.refuse.note | إذا عُملت هذه الساعات بتكليف فقد يكون أجرها حقًا للموظف. تأكد قبل الرفض. | If these hours were worked on assignment, the employee may be entitled to their pay. Check before refusing. |
| confirm.button / title | تأكيد الكشف / تأكيد كشف حضور {month} | Confirm the sheet / Confirm the {month} attendance sheet |
| confirm.after | بعد التأكيد لا تتغير هذه الأرقام إلا بإعادة فتح لها سبب. | After confirming, these numbers change only if the sheet is reopened with a reason. |
| confirm.notOver | يمكن التأكيد ابتداءً من {date}. | You can confirm from {date}. |
| confirm.must | بقي ما يغيّر الراتب ولم يُقرر بعد. أكمله ثم أكّد الكشف. | Some items change pay and are not decided yet. Settle them, then confirm. |
| confirm.reach | يلزم للتأكيد أن تشمل صلاحيتك كل موظفي الكشف. | To confirm, your access must cover every employee on the sheet. |
| confirm.changed | تغيّرت الأرقام بعد فتحك الصفحة. راجع الجديد ثم أكّد. | The numbers changed after you opened the page. Review the changes, then confirm. |
| confirm.already | الكشف مؤكد من قبل. أكّده {actor} في {time}. | The sheet is already confirmed by {actor} at {time}. |
| confirm.done | تأكد كشف {month}. يمكنك الآن حساب الرواتب. | The {month} sheet is confirmed. You can calculate payroll now. |
| nopunch.title | لا توجد أي بصمة في هذا الشهر | There are no punches in this month |
| nopunch.body | استورد ملف البصمات، أو أكّد الكشف بلا أثر على الرواتب إن كانت الشركة لا تسجل الحضور. | Import the punch file, or confirm with no effect on pay if the company does not record attendance. |
| nopunch.act | تأكيد بلا أثر على الرواتب | Confirm with no effect on pay |
| exclude.note | يُصرف راتبه دون أي أثر للحضور، ثم يظهر الفرق بعد معالجة أيامه. | The salary is paid with no effect from attendance. Once the days are settled, the difference appears. |
| reopen.title | إعادة فتح الكشف | Reopen the sheet |
| reopen.body | تبقى قراراتك محفوظة. يلزم تأكيد الكشف من جديد قبل إرسال المسير للاعتماد. | Your decisions are kept. The sheet must be confirmed again before the run can be sent for approval. |
| reopen.paid | دخل هذا الشهر في الرواتب. أي تغيير يظهر فرقًا في كشف الشهر التالي. | This month is already in payroll. Any change appears as a difference in the next sheet. |
| closed.rule | هذا اليوم في كشف مؤكد، فلا يتغير دوامه. أعد فتح الكشف أولًا. | This day is in a confirmed sheet, so its schedule cannot change. Reopen the sheet first. |
| closed.fact | حُفظ. هذا اليوم في كشف مؤكد، فسيظهر التغيير فرقًا ولن يتغير الراتب الصادر. | Saved. This day is in a confirmed sheet, so the change appears as a difference and the issued salary stays the same. |
| diff.was / now | كان: {value} / أصبح: {value} | Was: {value} / Now: {value} |
| diff.add | إضافة إلى راتب {month} | Add to the {month} salary |
| diff.ignore / outside | عدم الاحتساب / سُوّي خارج الرواتب | Do not count / Settled outside payroll |
| diff.against | هذا الفرق حسم من راتب الموظف. تأكد من سنده النظامي ومن إبلاغ الموظف قبل إضافته. | This difference is a deduction from the employee's salary. Check its legal basis and that the employee was told before adding it. |
| diff.line | فرق حضور {month} | Attendance difference, {month} |
| policy.unset | لم تحدد الشركة سياسة: {items}. لا يُحسم عنها شيء الآن. | The company has not set a policy for: {items}. Nothing is deducted for them now. |
| policy.legal | تحقق من السند النظامي في المصدر الرسمي قبل التفعيل. | Verify the legal basis at the official source before turning this on. |
| run.sheetOpen | كشف حضور {month} لم يُؤكد. يمكنك الحساب للتجربة، ولا يُرسل المسير للاعتماد قبل تأكيد الكشف. | The {month} attendance sheet is not confirmed. You can calculate as a trial, but the run cannot be sent for approval until it is confirmed. |
| run.sheetOk | أرقام الحضور من الكشف المؤكد. أكّده {actor} في {time}. | Attendance numbers come from the confirmed sheet, confirmed by {actor} at {time}. |
| run.sheetChanged | تغيّر كشف الحضور بعد حساب هذا المسير. أعد الحساب ليأخذ الأرقام الجديدة. | The attendance sheet changed after this run was calculated. Calculate again to use the new numbers. |
| run.live | يأخذ المسير الحضور كما هو وقت الحساب، دون كشف مؤكد. | This run uses attendance as it was at calculation time, without a confirmed sheet. |
| run.none | الحضور لا يؤثر على الرواتب حسب إعداد الشركة. | By company setting, attendance does not affect pay. |
| warn.otTwice | لهذا الموظف ساعات إضافية مقبولة في كشف الحضور. الإدخال اليدوي يُدفع زيادة عليها. | This employee has accepted overtime on the attendance sheet. A typed entry is paid on top of it. |
| mgr.title | تراجع فريقك فقط. القرار النهائي للموارد البشرية. | You review your own team. HR makes the final decision. |
| mgr.done | أنهيت مراجعة فريقي | My team is reviewed |
| me.open | لم يُؤكد كشف هذا الشهر بعد. راجع أيامك واطلب التصحيح الآن. | This month's sheet is not confirmed yet. Check your days and ask for corrections now. |
| me.confirmed | أُكّد كشف هذا الشهر في {date}. | This month's sheet was confirmed on {date}. |
| me.late | كشف هذا الشهر مؤكد. إذا اعتُمد طلبك يُراجَع الفرق في راتب لاحق. | This month's sheet is confirmed. If your request is approved, the difference is reviewed for a later salary. |
| draft.print | مسودة غير مؤكدة | Draft, not confirmed |
| empty.people | لا يوجد موظفون في هذا الكيان خلال الشهر. | This legal entity has no employees in this month. |
| empty.filter | لا توجد نتائج لهذه التصفية. | No results for this filter. |
| denied.decide | يمكنك الاطلاع فقط. القرار لمن لديه صلاحية إدارة الكشف. | You can view only. Deciding needs access to manage the sheet. |
Durations use `unit.*` (README §4). New term for the table of README §5: **كشف الحضور الشهري / Monthly attendance sheet**;
«تأكيد» for the sheet, «اعتماد» stays for the approvals chain.

## 15. Faults found in today's code (issue `2026-12-15_2350_attendance-payroll-gaps.md`)
| # | Fault | Where |
|---|-------|-------|
| F1 | Corrections and punches are accepted for days of a LOCKED pay month, with no effect and no notice | `corrections.rs submit`, `punches.rs create / import` never ask `payroll_locks` |
| F2 | Attendance (or leave) changed after the calculation is not noticed: the run can be approved and locked with old numbers | `runs.rs review / lock` check penalties and loans only |
| F3 | A run of an unfinished month can be sent and locked with only a payslip warning; the absences and lateness of the remaining days are never counted in any month | `runs.rs` `ATTENDANCE_PARTIAL` |
| F4 | An hours-per-week pattern: a week across two months is judged in neither month | `report.rs compute`, `complete` |
| F5 | An hours-per-day pattern: a missing punch also counts the whole required day as short hours | `compute.rs open_day` |
| F6 | Overtime never reaches payroll or any total, even when the pattern needs no approval; the T-0169 warning leaves it out | `compute.rs AttendanceTotals`, `payslips.rs` |
| F7 | A company that records no attendance: the default shift makes everyone absent on every work day, and payroll deducts those days | `lib.rs ensure_setup` + `runs.rs` |
| F8 | HR can enter a punch for himself with no second person | `punches.rs create` |
| F9 | The payroll warnings `ATTENDANCE_PARTIAL` and `NET_NEGATIVE` have no text in either language; the payslip page falls back to the raw code | `payroll.json`, `PayslipPage.tsx` |

## 16. Verify at the official source (claude-research, before the copy or rule ships)
| Point | Our rule ID | Until then |
|-------|-------------|------------|
| Wage of an absence day, and whether it sits outside the half-wage limit | R-DD-05, R-DD-06 | as today |
| Deducting the wage of late, early-leave and short minutes | R-DD-05 covers absence only | nothing unless the company chooses; `policy.legal` shown |
| Any deduction for a missed punch | none found | not offered |
| Taking back money paid in an earlier month, consent, limits | R-DD-01, R-DD-02, R-DD-09 | HR decides each one, with his written consent (T-0229) |
| Overtime: assignment, worked hours that HR refuses, daily and yearly limits, rest days and holidays | R-OT-01 … R-OT-06, R-WH-09 | warnings only |

## 17. Decisions
| # | Decision | Why |
|---|----------|-----|
| D1 | The sheet replaces the monthly summary page | Two pages with the same totals would disagree after a confirmation |
| D2 | Absence, overtime and differences must be decided; the rest warns or stops by setting (the card said: warn for all) | These three change pay and no policy answers them. Bulk keeps it fast |
| D3 | Late, early leave and short hours do not ask for a click each | HR's list must hold only what needs HR |
| D4 | Someone left out is paid without any attendance effect | Never deduct on unsettled days |
| D5 | A month without punches can be confirmed with no effect on pay | See F7: nobody should lose a salary because a file was not imported |
| D6 | Facts on closed days are accepted as differences; rule changes are refused (the card said: refuse corrections) | An employee's correction must not be lost, and a paid month must not change |
| D7 | A difference against the employee needs its own decision | Money and law |
| D8 | The missing-punch key exists, with no deducting value | Owner's rule: deducts nothing until chosen; no legal basis found |
| D9 | Payroll reads accepted overtime from the sheet, not through typed entries (the card said: becomes an entry) | An entry can be deleted or doubled; the payslip must equal the sheet |
| D10 | The manager's review never blocks HR | One absent manager must not stop salaries |
**For the Owner** — O1: are salaries paid before the month ends? Recommended: close at month end and pay after it; if
you pay earlier, choose a closing day and later days move to the next sheet. O2: may HR take money back in a later salary
when a difference is against the employee? Recommended: yes, one by one, after telling him, and only after the legal check.

## 18. API to add (contract first; shapes are the backend's to refine)
| Call | Purpose |
|------|---------|
| `GET /v1/time/sheets/{legal_entity_id}/{month}` | status, version, counts per type, policy, pay-run state, reviewed teams, `facts_key` |
| `GET …/employees` · `GET …/items?group&type&org_unit_id&opinion&q` | totals per person; exceptions (paged) |
| `POST …/decisions` (≤ 200, result per row) · `DELETE …/decisions/{id}` | decide, undo. Carries the facts it was based on; 409 `DAY_CHANGED` |
| `PUT` / `DELETE …/exclusions/{employee_id}` | leave out, undo |
| `POST …/opinions` · `POST …/team-review` | manager |
| `POST …/confirm` (`facts_key`, optional `without_effect` + reason) · `POST …/reopen` (reason) · `GET …/history` | §6.4, §6.5 |
| `GET /v1/time/sheet-differences?legal_entity_id&status` · `POST …/decide` | §7 |
| `GET …/pdf` · `GET …/xlsx` | §12 |
| `GET /v1/me/attendance-months/{month}` | §11, no employee id in the address |
- **Built in part 2a** (contract `ee7d7e1d`): sheet, employees, items, decisions, exclusions, opinions, team review. Refinements: each row carries
  its own `facts_key`; one decision in a call answers with its error, several answer row by row with 200. The sheet's `facts_key` and the
  pay-run state come with part 2b, because only confirming uses them.
- **Built in part 2b** (contract `ccba1be9`, `3bb6c601`): the other calls, and `GET /v1/time/sheets?month=` (the sheets the caller reaches).
  More codes: `OUT_OF_REACH`, `NOT_CONFIRMED`, `HAS_PUNCHES`, `PAYROLL_BUSY`, `DIFFERENCE_SETTLED`, `ALREADY_DECIDED`, `NO_OPEN_SHEET`,
  `NOT_ON_SHEET`, `RECOVERY_OFF`. The PDF has the Gregorian month only for now:
  decided by claude-orch on 2026-12-16 (issue `2026-12-16_0230_sheet-pdf-hijri-month.md`, closed; backlog).
- Codes: `NOT_OVER`, `ITEMS_OPEN`, `SHEET_CHANGED`, `ALREADY_CONFIRMED`, `SHEET_CONFIRMED`, `PAYROLL_SENT`, `OWN_RECORD`.
- Attendance must know the pay-run state: extend the port `PayrollLocks` (today: LOCKED or not) to
  none / open / sent / approved / locked. Payroll reads the sheet through the attendance crate.
- Confirm, reopen, and the run's calculate, review and lock must not pass each other: one locks the sheet row, the other
  reads it, and neither waits while holding rows the other needs (pattern of `time_locks.rs`).
- A difference is recorded in the same transaction as the fact that causes it, so none depends on someone opening a page.
- T-0168 adds `needs_recalculation` for typed entries on its branch: extend the same flag, do not add a second one.
- Tables (all with `tenant_id`, RLS, isolation tests): sheet, sheet version, confirmed day, decision, opinion, exclusion,
  difference, event. Reasons never go to logs or notices.

## 19. How the Owner tries it (invented data)
Preparation: one entity, last month finished, pay run not created. سارة: basic 5,000 + housing 1,000, 8 hours a day, one
absence, one day with only a check-in. ماجد: same pay, two extra hours on one day. خالد: two extra hours on another.
1. «الحضور» ← «كشف الحضور الشهري»: the list shows the absence, the missing punch and two overtime rows, with the count.
2. Missing punch → [إكمال الوقت] 17:00 and a reason: the row leaves and the count drops by one.
3. Press [تأكيد الكشف] now: it says what is left and does not confirm.
4. سارة's absence → [تأكيد الغياب]. Accept ماجد's two hours; refuse خالد's with a reason.
5. [تأكيد الكشف]: the summary shows 1 absence day, 2 accepted hours, 2 refused. Confirm. Your name and time appear.
6. Try to change سارة's schedule on a day of that month: refused, with the way to reopen.
7. Calculate the run: سارة loses one day = 200.00; ماجد gets 2 hours = 70.83; خالد gets nothing. Print the sheet and
   compare it with the payslips.
8. Reopen with a reason, change one decision, confirm: the run asks to be calculated again and cannot be sent before.
9. Calculate, send, approve, lock. Then add a correction for سارة's absence day and approve it: the old payslip is the
   same, and the next month's sheet shows «كان: غياب، أصبح: حاضر».
10. [إضافة إلى راتب …] and confirm next month's sheet: her next payslip has «فرق حضور» +200.00.
11. Sign in as the manager: only his team, no confirm button. Sign in as سارة: her own month, decision and reason.
12. Open the page on a phone and repeat step 4.

## 20. Checks for the builders
1. Payroll from a confirmed sheet equals the sheet, person by person; source LIVE gives today's numbers to the halala.
2. UNSET and NONE give the same pay; UNSET keeps the warning. No day is priced twice (absent + short, missing punch +
   short, missed period + early leave); F4 and F5 have their own tests.
3. A fact arriving during a confirmation is either in the version or a difference; never neither, never both.
4. One difference is paid once, also after recalculation, a refused lock and a second change of the same day.
5. Two people confirm at once: one succeeds, the other gets the name and time.
6. Role × action matrix for the three new permissions; own row refused; another company's ids give 404.
7. A printed open sheet says it is a draft; Excel text starting with `=` stays text.
8. Arabic and English, 320 and 390 px, keyboard only, screen reader names with person and day.
