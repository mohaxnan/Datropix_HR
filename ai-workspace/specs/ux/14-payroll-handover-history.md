# 14 — Payroll slice 1: deduction from the employee's file, handover sheet, salary history

> Card T-0168 (B1, B2, W1, W2) · Status: DRAFT v1.0, **spec only — the build waits for the Owner's yes** (claude-ux,
> 2026-12-15) · Conventions, states, terms, accessibility baseline: README.md · Inventory read on `origin/main`
> `cf7bbbde` (code reading, nothing was run). Names and amounts here are invented. **[D#]** = decision (§9).

## 0. The result in the Owner's words (ملخص لصاحب المشروع)
1. تفتح ملف الموظف وتضغط «إضافة حسم». قبل الحفظ تقرأ جملة تقول: كم، وباسم ماذا، وفي راتب أي شهر.
2. تعيد حساب المسير من نفس المكان، فترى الحسم باسمه في قسيمة الموظف.
3. بعد الاعتماد والقفل تضغط «كشف تسليم الرواتب»: من تسلّمه، وكم له، وأين يوقّع.
4. ترجع لملف الموظف فتجد «الرواتب السابقة»: كل شهر بإجماليه وحسمياته وصافيه، ومجموع السنة.
5. النظام لا يقول «صُرف» في هذه المرحلة، لأنه لا يعرف ذلك بعد. التوقيع على الورق هو الإثبات.

**Out of scope (slice 2 or later):** paid status and payment date, payment method, holding a salary, returned
transfers, proof files, own type names, bulk entry from Excel, repeating deductions, editing an entry (delete and add
again), corrections linked to a locked month, accounting entry, bank file changes.

## 1. What exists and what is missing
| Need | Exists today | Missing |
|------|--------------|---------|
| Add an entry | `POST /v1/payroll/runs/{run_id}/entries`, `DELETE …/entries/{entry_id}` (`payroll.run.manage`; DRAFT / CALCULATED only, else 409 `status: RUN_NOT_OPEN`; 400 `employee_id: NOT_IN_RUN`); 11 named types + overtime; `EntryDialog` inside `PayrollRunPage.tsx` | the dialog on the employee's file (extract it, fix the employee, choose the month) — web only |
| Know the month | `GET /v1/payroll/runs?legal_entity_id=` (newest first, with status); `GET /v1/people/employees/{id}` gives `legal_entity_id`; `POST /v1/payroll/runs` opens a month | the rule in §2.2 — web only, no API |
| Entries of one employee | only per run, all employees: `GET /v1/payroll/runs/{run_id}/entries` | **gap G1** `GET /v1/payroll/employees/{employee_id}/pay-history?year=` |
| Salary history | own list only: `GET /v1/me/payslips` (LOCKED). HR must know the run: `GET /v1/payroll/runs/{run_id}/payslips/{employee_id}` | **gap G1** (same endpoint) |
| Entry really enters the net | a hint asks for a recalculation; `runs.rs review()` checks the status only, so **an entry added after the calculation can be sent for approval and locked without being in any payslip** | **gap G2** `needs_recalculation` on the run + a refusal when sending |
| Handover rows | `GET /v1/reports/payroll?run_id=&org_unit_id=` has number, names, department, gross, deductions, net (used for the preview) | **gap G3** PDF and Excel of the sheet |
| A4 Arabic document | Typst through the `documents` crate (`render_pdf`, 2 MB limit), used by payslip and letters; `window.print()` on some screens | a layout file `handover.typ`. Not `window.print()`: the browser cannot promise "page 2 of 5" |
| Excel | `reports/src/xlsx.rs` (right-to-left, text never a formula) | total row and print setup in that writer |
| Names in Excel | `payslip_pdf::line_label` (built-in types); company component names only per employee, private | **gap G4** names in the payroll report (JSON + Excel) |
| Company component names on the on-screen payslip | the PDF prints them, the screen shows the code (`PHONE`) — backlog t167-3 | **gap G5** names in the single-payslip answer |

Known limit, unchanged: a payslip freezes amounts and employee number, not the name and department (t129-2). The sheet
and the report show the name and department **as they are on the day of printing**.

---

## 2. Deduction or addition from the employee's file
### 2.1 Entry point and layout
«الموظفون» ← الموظف ← tab «الراتب ومكوناته» (`/people/employees/{id}?tab=pay`). New order of the tab: **open month**,
**additions and deductions**, **previous salaries** (§4), then today's two sections (contract components, recurring
allowances) and the monthly total, unchanged. New sections load on their own; a failure in one does not hide the others.
```
┌ الراتب ومكوناته ───────────────────────────────────────────────────────────┐
│ ┌ راتب ديسمبر 2026 ─────────────────────────────────────────────────────┐ │
│ │ (محسوب)  الصافي حتى الآن 5,265.00 ر.س     افتح القسيمة · افتح المسير     │ │
│ │ لم يُقفل المسير بعد، وقد يتغير المبلغ.                                   │ │
│ │ [ + إضافة حسم ]  [ + إضافة مبلغ ]                                       │ │
│ └───────────────────────────────────────────────────────────────────────┘ │
│ إضافات وحسميات أُدخلت يدويًا                              السنة ⟨2026 ▾⟩   │
│  ديسمبر 2026 · محسوب                                                     │
│   حسم   مخالفة مرورية     −150.00 ر.س   ملاحظة: …              [ حذف ]    │
│  نوفمبر 2026 · مقفل                                                      │
│   إضافة  مكافأة           +500.00 ر.س                                    │
│  الغياب والتأخير والسلف والجزاءات والتأمينات يحسبها النظام، وتجدها في القسيمة. │
│ الرواتب السابقة … (§4)                                                   │
│ مكونات العقد … · بدلات شهرية إضافية …                                     │
└──────────────────────────────────────────────────────────────────────────┘
```
| Element | Does | Who |
|---------|------|-----|
| [+ إضافة حسم] / [+ إضافة مبلغ] | opens §2.3 with the item set to «حسم» / «إضافة»; both can still change to «عمل إضافي» | `payroll.run.manage` |
| افتح القسيمة / افتح المسير | existing payslip page (only once calculated) / run page | `payroll.run.read` |
| Year | one picker for this list and §4: the years that hold data, newest first | reader |
| [حذف] | only in a DRAFT / CALCULATED month; confirm dialog `del.*` (today's run page deletes without asking; it gets the same dialog) | `payroll.run.manage` |

### 2.2 Which month does it enter? **[D1]**
Runs of the employee's legal entity (one run per entity and month). "Open" = DRAFT or CALCULATED.
| # | Situation | What the screen says and offers |
|---|-----------|--------------------------------|
| M1 | one open run | that month, no question. DRAFT: «يدخل عند حساب المسير». CALCULATED: «يدخل بعد إعادة حساب المسير» |
| M2 | several open runs | required field «راتب شهر», each with its status; preselected: this month if open, else the oldest open one |
| M3 | none open, and this month has no run (or there is no run at all) | `open.none` + [أنشئ مسير {month}] for **this** month |
| M4 | none open, newest run sent for approval (REVIEWED) | `open.reviewed`: the item cannot enter that month unless the request is cancelled or rejected (the run then goes back to «محسوب»); link to the request, or [أنشئ مسير {next}] |
| M5 | none open, newest run APPROVED | `open.approved` + [أنشئ مسير {next}] |
| M6 | none open, newest run LOCKED | `open.locked` + [أنشئ مسير {next}] |
| M7 | changed in between: the server answers 409 RUN_NOT_OPEN | dialog stays open **with what was typed**, message `err.closed`, months are read again |
| M8 | the employee is not paid in that month (ended before, hired after, inactive, moved to another entity): 400 NOT_IN_RUN | `err.notInRun` next to the month |

Rules are read top to bottom; M3 comes before M4–M6. {next} = the month after the newest run. Creating is one explicit
button in the dialog: it calls `POST /v1/payroll/runs`, the new run is a draft, then the form continues with that month.
409 DUPLICATE (someone else just created it) → read the runs again and continue. The item is **never** moved to another
month silently.

### 2.3 The dialog (today's `EntryDialog`, reused)
```
┌ إضافة حسم · موظف تجريبي 1  E-001 ─────────────────── [×] ┐
│ راتب شهر *       ⟨ ديسمبر 2026 · محسوب ▾ ⟩   (نص إن كان واحدًا) │
│ البند *          ⟨ حسم ▾ ⟩                                 │
│ النوع *          ⟨ مخالفة مرورية ▾ ⟩                        │
│ المبلغ بالريال *  ⟨ 150 ⟩                                  │
│ ملاحظة           ⟨ ⟩  لا تظهر للموظف ولا في قسيمته           │
│ ┌ قبل الحفظ ──────────────────────────────────────────┐   │
│ │ سيُحسم 150.00 ر.س من راتب ديسمبر 2026 باسم «مخالفة   │   │
│ │ مرورية». يُجمع في عمود «الحسميات» في المسير، ويظهر     │   │
│ │ باسمه في قسيمة الراتب.                                │   │
│ └─────────────────────────────────────────────────────┘   │
│                                     [ إلغاء ] [ احفظ الحسم ] │
└───────────────────────────────────────────────────────────┘
```
| Field | Rules |
|-------|-------|
| الموظف | fixed, in the title; never a field here |
| راتب شهر * | §2.2 |
| البند * | حسم · إضافة · عمل إضافي; changing it clears «النوع» (as today) |
| النوع * | the 5 additions / 6 deductions of T-0167; hidden for overtime |
| المبلغ بالريال * | > 0, two decimals, Arabic or Western digits (today's parser) |
| ساعات العمل الإضافي * | overtime only; «4» or «2:30» |
| ملاحظة | ≤ 200 characters; required with «أخرى»; seen by HR only |
| Preview sentence | polite live region; shown once type and amount are valid; overtime: `pre.overtime` (no amount promised: the system prices it) |
| Same entry twice | same month, item, type and amount already there → warning `dup`, does not block |

### 2.4 After saving
- The dialog closes, focus returns to the button that opened it, the new row is in the list and `saved.*` is announced.
- DRAFT: «يظهر في الراتب عند حساب المسير».
- CALCULATED: warning on the open-month card `recalc.need` + [أعد حساب المسير الآن] (`POST …/calculate`). It recalculates
  **all** employees of the run, and the text says so. Until then the net is labelled «الصافي قبل آخر تغيير».
- If the employee's manual deductions pass half the wage, the existing warning is shown after the calculation (the
  system does not cut manual deductions).
- **The same guard on the run page (G2) [D2]:** a run with changed entries shows `recalc.need` at the top, and
  sending for approval is refused by the server (409 `run: ENTRIES_CHANGED`) with the same recalculation button. Adding
  and deleting both raise it; calculating clears it; a refused lock (loans or penalties changed) raises it too.

### 2.5 States
| State | Shows |
|-------|-------|
| Loading | skeleton per section |
| Empty | `list.empty` (the year has no entries); buttons stay |
| Error | existing error panel with retry, per section; a failed save keeps the typed values |
| May read, not manage | lists and links; no add, delete, create or recalculate buttons |
| May manage, but M3–M6 | the buttons are active; the dialog explains and offers the month that works |
| No permission | tab content = existing denied state (403). Line managers and employees never see salaries here |
| No contract | `open.noContract` on the card: no salary is calculated for him |

Phone (390 px): the two buttons are full width, one under the other, 44 px high. An entry is a card: item and type,
amount at the end side, month heading above. The dialog is full height with the action row always visible.

---

## 3. Handover sheet — «كشف تسليم الرواتب»
### 3.1 Entry point
Run page: button «كشف تسليم الرواتب» next to the bank-file button, for APPROVED and LOCKED runs, to holders of
`payroll.run.read` **and** `reports.payroll.read` (the same pair as the payroll report; no new permission **[D3]**).
Other statuses: no button. New page `/payroll/runs/{run_id}/handover`; the department choice is kept in the URL, the
chosen employees are not.

A run belongs to one legal entity. «كل موظفي المسير» therefore means everyone in **this** run; a company with two legal
entities has one sheet for each.

### 3.2 Page
```
┌ كشف تسليم الرواتب · نوفمبر 2026 ───────────────────────────────────────────┐
│ {الكيان النظامي}  (مقفل)                         العودة إلى المسير           │
│ من يشمل الكشف؟                                                            │
│ (•) كل موظفي المسير   ( ) قسم واحد ⟨ ▾ ⟩   ( ) موظفون أختارهم               │
│ ⓘ كل من يوقّع على الكشف يرى رواتب من معه في الورقة. لتسليم سري اختر موظفًا واحدًا. │
│ 3 موظفين · المبلغ المطلوب تسليمه 9,326.25 ر.س   [ نزّل PDF للطباعة ] [ نزّل Excel ] │
│ م  الرقم   الاسم            القسم     الإجمالي   الحسميات    الصافي            │
│ 1  E-001  موظف تجريبي 1    الإدارة   6,000.00    735.00   5,265.00          │
│ 2  E-002  موظف تجريبي 2    المستودع  4,500.00    438.75   4,061.25          │
│ 3  E-003  موظف تجريبي 3    المستودع      0.00      0.00       0.00  لا مبلغ  │
│    المجموع                         10,500.00  1,173.75   9,326.25          │
└──────────────────────────────────────────────────────────────────────────┘
```
| Control | Rules |
|---------|-------|
| قسم واحد | existing department select; includes the departments under it, and says so |
| موظفون أختارهم | a checkbox per row, search by name or number, "select all shown", count of chosen; 1–500; a choice survives the search |
| Table | from the existing report JSON, by employee number — the same order as the PDF and Excel **[D8]** |
| Employee name | link to his payslip in this run |
| Net ≤ 0 | stays in the list, says «لا مبلغ للتسليم», not counted in the amount to hand over |
| Whole run, but fewer people than the run has | warning `hs.part` with both numbers (limited access, or a record changed); the PDF prints it too |

### 3.3 The printed document (PDF, Typst) **[D4]**
A4 landscape, right-to-left, 12 mm margins, Western digits, Gregorian month; English version when the interface is
English (mirrored).
```
 {الكيان النظامي}                                         كشف تسليم الرواتب
 راتب شهر: نوفمبر 2026    المسير: مقفل في 2026-12-01    المرجع: PR-1A2B3C4D
 يشمل: كل موظفي المسير (3 من 3)          طُبع في 2026-12-15    العملة: ريال سعودي
 ┌──┬───────┬─────────────┬─────────┬─────────┬────────┬─────────┬──────────┬────────┐
 │م │ الرقم │ الاسم        │ القسم    │ الإجمالي │الحسميات│ الصافي   │ التوقيع   │ التاريخ │
 ├──┼───────┼─────────────┼─────────┼─────────┼────────┼─────────┼──────────┼────────┤
 …
 │   المجموع · العدد 3                │10,500.00│1,173.75│ 9,326.25│          │        │
 └────────────────────────────────────┴─────────┴────────┴─────────┴──────────┴────────┘
  لهم مبلغ للتسليم: 2          المبلغ المطلوب تسليمه: 9,326.25 ريال
  أعدّه                     راجعه                    اعتمده
  الاسم / التوقيع / التاريخ   الاسم / التوقيع / التاريخ   الاسم / التوقيع / التاريخ
 ─────────────────────────────────────────────────────────────────────────────────────
 هذا الكشف لا يعني أن الراتب صُرف. يثبت الاستلام توقيع الموظف وتاريخه.      صفحة 1 من 1
```
- On **every** page: entity, title, month, reference, table header, footer note, «صفحة n من m».
- Row height ≥ 10 mm (room to sign); a row is never split; the total and the three boxes stay together and are never
  alone on a page without at least one employee row.
- Signature cell for net ≤ 0: «لا مبلغ للتسليم». Long names wrap; nothing is cut.
- The three boxes are **empty for handwriting**. The system does not fill in a name, so it never signs for anyone.
- «الحسميات» on the sheet, in Excel and in §4 is the payslip's full deduction total, the employee's GOSI share
  included, so gross − deductions = net on every row. (The run table shows GOSI in its own column: unchanged.)
- Not printed: identity number, IBAN, mobile, notes, types of deduction.
- Amounts come from the stored payslips, never recalculated. Reference = short run id.
- **APPROVED but not locked [D5 — Owner question 1]:** a refused lock can still send the run back for recalculation, so
  this paper is a review copy: `hs.review` banner on every page and **no** signature or date column. The screen shows
  the same text and a link to the run to lock it.

### 3.4 One paper per employee — only if the Owner says yes (question 2) **[D6]**
Extra choice «ورقة لكل موظف»: the same file with one page per person (his row as a small table, his signature and date,
the footer note), so nobody sees another salary. People without an amount are left out, and the screen says how many.
Same request with `layout: PER_EMPLOYEE`.

### 3.5 Excel
Same people, order, columns and totals as the PDF on one sheet «كشف التسليم»: empty «التوقيع» and «التاريخ» columns
(review copy: without them), amounts as numbers, total row outside the filter, landscape A4, header row repeated and page
numbers when printed; plus the existing information sheet with month, entity, status, coverage and the "not paid" note.
Arabic, like every report workbook today.

### 3.6 States
| State | Shows |
|-------|-------|
| Loading / error | existing skeleton / error panel with retry |
| Run not approved (opened by link) | `hs.notReady` + link to the run; no table |
| Nobody chosen | the buttons stay active; pressing one shows `hs.pick` and focuses the list |
| Empty department | `hs.emptyDept` |
| Preparing | «جارٍ تجهيز الملف…», button busy, announced |
| File failed | message under the buttons; the choice is kept |
| More than 1,000 people | 422 `TOO_MANY_ROWS` → `hs.tooMany` |
| No permission | existing denied state |

Phone: choice, totals and the two buttons first; people as cards (name, number, department, net; gross and deductions on
a second line). The file is the same A4 file.
Every PDF and Excel is written to the audit log: who, which run, which choice, how many rows — no names or amounts.

---

## 4. «الرواتب السابقة» in the employee's file
Entry point: the same tab, under the entries list.
```
│ الرواتب السابقة                                          السنة ⟨2026 ▾⟩  │
│ الشهر           الإجمالي      الحسميات      الصافي                         │
│ نوفمبر 2026    6,000.00       735.00     5,265.00   افتح القسيمة           │
│ أكتوبر 2026    6,000.00       585.00     5,415.00   افتح القسيمة           │
│ مجموع 2026    12,000.00     1,320.00    10,680.00   (شهران)              │
│ تعرض القائمة الأشهر التي أُقفل مسيرها. القفل يعني أن المبلغ نهائي، ولا يعني أنه صُرف. │
```
- Only LOCKED months are rows, and only they are in the total **[D7]**. A calculated or approved month is on the
  open-month card above with its status, never mixed into history.
- Total of the **payroll months** of that calendar year, from the server. If the employee moved between legal entities in
  the year, both appear, with the entity name under the month.
- Payslip page (exists): add a second link «ملف الموظف», so the way back is clear; company components show their names
  (G5); «تنزيل PDF» for HR uses the existing `GET …/payslips/{employee_id}/pdf`.
- Former employees keep their history.

| State | Shows |
|-------|-------|
| Empty | `hist.empty`; if a run is open, the card above says which month |
| Loading / error / denied | per section, as §2.5 |
| Phone | one card per month: month, net large, gross and deductions under it, the whole card opens the payslip (≥ 44 px); the year total is the last card |

### Who sees what
| Person | Sees |
|--------|------|
| `payroll.run.read` (account owner, HR admin, HR officer by default) | everything in §2 and §4 |
| + `payroll.run.manage` (account owner, HR admin by default) | add, delete, create the month, recalculate |
| Line manager | no salary at all |
| The employee | unchanged: `/me/payslips`, his own LOCKED months, with the PDF that names each deduction. He does **not** see entries of an open month, HR notes, this tab or any handover sheet. His year total and on-screen payslip are T-0159 W2 (spec 12 §9) and are not built twice |

---

## 5. Payroll report Excel: names instead of codes
Entry point: «التقارير» ← الرواتب ← «تصدير Excel» (exists). Sheet «حسب المكون»: column «رمز المكون» becomes «البند» with the
Arabic name.
- Same order of names as the payslip PDF: system lines → the company's own component name → entry types → an old
  unknown code made readable. A component with different names for different employees: the newest name.
- Two codes are never merged, even with the same name; those rows then add the code in brackets.
- Information sheet: month, entity and department **names** instead of the three ids.
- The report on screen gets the same names for company components (today it shows `PHONE`).
- One word for deductions in the report (screen and Excel), payslip PDF and «قسائم راتبي»: «الحسميات» (today also
  «المستقطعات» and «الاستقطاعات»). English stays "Deductions".
- States, permissions and phone behaviour of the report: unchanged.

---

## 6. API to add (contract first)
| Gap | Change | Notes |
|-----|--------|-------|
| G1 | `GET /v1/payroll/employees/{employee_id}/pay-history?year=YYYY` → `{ employee_id, year, years[], months[], locked_totals { months, gross_amount, deduction_amount, net_amount } }`; month = `{ run_id, legal_entity_id, month, period_start, period_end, status, needs_recalculation, locked_at (nullable), payslip (nullable) { payslip_id, gross_amount, deduction_amount, net_amount, warnings[] }, entries: RunEntry[] }` | `payroll.run.read`; 404 unknown employee; newest first; a month is listed when he has a payslip or an entry in it. No `year` → newest year with data, else this year |
| G2 | `PayrollRun.needs_recalculation: bool`; 409 `run: ENTRIES_CHANGED` on `POST …/review` | migration: one boolean column on `payroll_runs`, set under the run's row lock. Comparing times is not enough: a deleted entry leaves no trace and two transactions can overlap |
| G3 | `POST /v1/reports/payroll/handover/pdf` and `…/xlsx`, body `{ run_id, org_unit_id?, employee_ids? (1–500), language?: AR \| EN }` (`language` for the PDF only; `layout?: LIST \| PER_EMPLOYEE` only with D6) | POST because a list of people does not fit a URL. `org_unit_id` together with `employee_ids` → 422; 409 `status: RUN_NOT_APPROVED`; 422 `employee_ids: NOT_IN_RUN` for anyone outside the run or the caller's reach; 422 TOO_MANY_ROWS |
| G4 | `ComponentTotal.name_ar`, `name_en` in `GET /v1/reports/payroll`; names in `/xlsx` | names read through a `payroll` function; `reports` never queries payroll tables |
| G5 | `Payslip.component_names: [{ code, name_ar, name_en }]`, filled by the single-payslip reads (HR and own), empty in lists | same source as the PDF |

No new library, no new permission, no change to the calculation. `reports` starts to use the existing `documents` crate.

## 7. Copy (Arabic first)
Keys in the `payroll` namespace unless noted. Counts use the i18next plural forms (zero, one, two, few, many, other).
| Key | Arabic | English |
|-----|--------|---------|
| open.title | راتب {{month}} | {{month}} salary |
| open.net | الصافي حتى الآن | Net so far |
| open.netStale | الصافي قبل آخر تغيير | Net before the last change |
| open.notLocked | لم يُقفل المسير بعد، وقد يتغير المبلغ. | The run isn't locked yet, so the amount may change. |
| open.noContract | لا يوجد عقد ساري، لذلك لا يُحسب له راتب. | No contract in force, so no salary is calculated. |
| open.payslip / open.run | افتح القسيمة / افتح المسير | Open payslip / Open run |
| add.deduction / add.addition | إضافة حسم / إضافة مبلغ | Add deduction / Add amount |
| add.month | راتب شهر | Salary month |
| add.save.DEDUCTION / ADDITION / OVERTIME | احفظ الحسم / احفظ الإضافة / احفظ الساعات | Save deduction / Save addition / Save hours |
| pre.deduction | سيُحسم {{amount}} ر.س من راتب {{month}} باسم «{{type}}». يُجمع في عمود «الحسميات» في المسير، ويظهر باسمه في قسيمة الراتب. | SAR {{amount}} will be deducted from the {{month}} salary as “{{type}}”. It counts in the run's “Deductions” column and appears by name on the payslip. |
| pre.addition | سيُضاف {{amount}} ر.س إلى راتب {{month}} باسم «{{type}}». يُجمع في عمود «البدلات والإضافات» في المسير، ويظهر باسمه في قسيمة الراتب. | SAR {{amount}} will be added to the {{month}} salary as “{{type}}”. It counts in the run's “Allowances and additions” column and appears by name on the payslip. |
| pre.overtime | سيُضاف العمل الإضافي ({{hours}}) إلى راتب {{month}}. يحسب النظام قيمته عند حساب المسير. | Overtime ({{hours}}) will be added to the {{month}} salary. The system prices it when the run is calculated. |
| dup | يوجد بند بنفس النوع والمبلغ في هذا الشهر. احفظ فقط إن كان بندًا آخر. | This month already has an item with the same type and amount. Save only if this is another one. |
| open.none | لا يوجد مسير مفتوح. أنشئ مسير {{month}} أولًا ليدخل البند فيه. | No payroll run is open. Create the {{month}} run first, so the item can enter it. |
| open.reviewed | مسير {{month}} أُرسل للاعتماد ولا يقبل بنودًا جديدة. لإدخال البند فيه يجب إلغاء طلب الاعتماد أو رفضه. أو أدخله في راتب {{next}}. | The {{month}} run was sent for approval and takes no new items. To add this item there, the approval request must be cancelled or rejected. Or put it in the {{next}} salary. |
| open.approved | مسير {{month}} معتمد ولا يقبل بنودًا جديدة. يمكنك إدخال البند في راتب {{next}}. | The {{month}} run is approved and takes no new items. You can put the item in the {{next}} salary. |
| open.locked | مسير {{month}} مقفل ولا يتغير. يمكنك إدخال البند في راتب {{next}}. | The {{month}} run is locked and doesn't change. You can put the item in the {{next}} salary. |
| open.create | أنشئ مسير {{month}} | Create the {{month}} run |
| open.created | أُنشئ مسير {{month}} بحالة مسودة. أكمل البند. | The {{month}} run was created as a draft. Finish the item. |
| err.closed | تغيّرت حالة المسير قبل الحفظ، ولم يُحفظ البند. اختر الشهر من جديد؛ ما كتبته باقٍ. | The run's status changed before saving, and the item wasn't saved. Choose the month again; what you typed is still here. |
| err.notInRun | هذا الموظف ليس ضمن رواتب {{month}}. راجع تاريخ المباشرة أو نهاية الخدمة. | This employee isn't paid in {{month}}. Check the hire date or the end date. |
| saved.draft | حُفظ البند، ويظهر في الراتب عند حساب المسير. | Item saved. It shows in the salary when the run is calculated. |
| saved.calculated | حُفظ البند، لكنه لم يدخل الصافي بعد. | Item saved, but it isn't in the net yet. |
| recalc.need | تغيّرت بنود مسير {{month}} بعد حسابه. أعد الحساب لتدخل التغييرات في الرواتب؛ لا يُرسل المسير للاعتماد قبل ذلك. | Items of the {{month}} run changed after it was calculated. Recalculate to include them; the run can't be sent for approval before that. |
| recalc.now | أعد حساب المسير الآن | Recalculate the run now |
| recalc.hint | يُعاد الحساب لكل موظفي المسير. | This recalculates every employee in the run. |
| list.title | إضافات وحسميات أُدخلت يدويًا | Additions and deductions entered by hand |
| list.auto | الغياب والتأخير والسلف والجزاءات والتأمينات يحسبها النظام، وتجدها في القسيمة. | Absence, lateness, loans, penalties and GOSI are calculated by the system. You find them on the payslip. |
| list.empty | لا توجد إضافات أو حسميات مُدخلة في {{year}}. | No additions or deductions entered in {{year}}. |
| del.title | حذف «{{type}}» من راتب {{month}}؟ | Delete “{{type}}” from the {{month}} salary? |
| del.text | لن يدخل في الراتب. يبقى الحذف في سجل التدقيق. | It won't count in the salary. The deletion stays in the audit log. |
| hist.title | الرواتب السابقة | Previous salaries |
| hist.note | تعرض القائمة الأشهر التي أُقفل مسيرها. القفل يعني أن المبلغ نهائي، ولا يعني أنه صُرف. | The list shows months with a locked run. Locked means the amount is final; it doesn't mean it was paid. |
| hist.empty | لا يوجد شهر مقفل لهذا الموظف بعد. | This employee has no locked month yet. |
| hist.total / hist.year | مجموع {{year}} / السنة | {{year}} total / Year |
| payslip.employeeFile | ملف الموظف | Employee's file |
| hs.title | كشف تسليم الرواتب | Salary handover sheet |
| hs.who | من يشمل الكشف؟ | Who is on the sheet? |
| hs.all / hs.dept / hs.some | كل موظفي المسير / قسم واحد والأقسام التابعة له / موظفون أختارهم | Everyone in the run / One department and those under it / Employees I choose |
| hs.privacy | كل من يوقّع على الكشف يرى رواتب من معه في الورقة. لتسليم سري اختر موظفًا واحدًا. | Everyone who signs sees the salaries of the others on the page. For a private handover choose one employee. |
| hs.due | المبلغ المطلوب تسليمه | Amount to hand over |
| hs.none | لا مبلغ للتسليم | Nothing to hand over |
| hs.pdf / hs.xlsx | نزّل PDF للطباعة / نزّل Excel | Download PDF to print / Download Excel |
| hs.notReady | يُطبع الكشف بعد اعتماد المسير. حالته الآن: {{status}}. | The sheet can be printed once the run is approved. Its status now: {{status}}. |
| hs.review | نسخة للمراجعة: المسير معتمد ولم يُقفل، وقد تتغير المبالغ. اقفل المسير لتطبع كشف التوقيع. | Review copy: the run is approved but not locked, and amounts may change. Lock the run to print the sheet for signatures. |
| hs.pick | اختر موظفًا واحدًا على الأقل. | Choose at least one employee. |
| hs.part | الكشف يشمل {{n}} من {{total}} في المسير. راجع صلاحيتك أو بيانات الموظفين الناقصين قبل التسليم. | The sheet covers {{n}} of {{total}} in the run. Check your access or the missing employees' records before handing over. |
| hs.emptyDept | لا يوجد في هذا القسم موظفون ضمن المسير. | This department has no employees in the run. |
| hs.tooMany | العدد أكبر من أن يُطبع في ملف واحد. اختر قسمًا. | Too many people for one file. Choose a department. |
| hs.sign / hs.date | التوقيع / التاريخ | Signature / Date |
| hs.prepared / checked / approved | أعدّه / راجعه / اعتمده | Prepared by / Checked by / Approved by |
| hs.foot | هذا الكشف لا يعني أن الراتب صُرف. يثبت الاستلام توقيع الموظف وتاريخه. | This sheet doesn't mean the salary was paid. The employee's signature and date prove receipt. |
| hs.page | صفحة {{n}} من {{total}} | Page {{n}} of {{total}} |
| reports: payroll.deductions · me: payslips.colDeductions | الحسميات | Deductions |

## 8. Acceptance steps the Owner can follow (خطوات التجربة)
Local demo, invented data. `payroll.demo` enters and prints, `tenant.admin` approves. The demo starts with last month
locked and this month as a draft.
1. بحساب `payroll.demo`: «الرواتب» ← مسير الشهر الماضي المقفل ← اضغط اسم موظف ← «ملف الموظف» ← «الراتب ومكوناته».
   **ترى** الشهر الماضي في «الرواتب السابقة»، ومجموع السنة، وتنبيهًا أن القفل لا يعني الصرف.
2. اضغط «إضافة حسم»، واختر «مخالفة مرورية»، واكتب 150. **تقرأ** قبل الحفظ المبلغ والاسم والشهر. احفظ.
   **ترى** الحسم في القائمة تحت هذا الشهر.
3. «افتح المسير» ← «احسب المسير» ← اضغط اسم الموظف نفسه. **ترى** «مخالفة مرورية 150.00» في الحسميات.
4. ارجع لملفه وأضف «مكافأة» بمبلغ 200. **ترى** تنبيهًا أن الصافي لم يتغير بعد. افتح المسير واضغط الإرسال للاعتماد:
   **يرفض** ويطلب إعادة الحساب. أعد الحساب وافتح القسيمة: **ترى** «مكافأة 200.00». ثم أرسل.
5. ارجع لملفه واضغط «إضافة حسم». **يقول لك** إن المسير أُرسل للاعتماد، ويعرض عليك الشهر التالي. أغلق النافذة.
6. بحساب `tenant.admin`: اعتمد المسير. بحساب `payroll.demo`: «كشف تسليم الرواتب». **ترى** أنها نسخة للمراجعة بلا توقيع.
7. اقفل المسير، وافتح الكشف، ونزّل PDF واطبعه. **ترى** كل موظف بصافيه وخانة توقيعه، والمجموع والعدد، والخانات الثلاث،
   ورقم الصفحة. قارن مجموع الصافي بصافي المسير: نفس الرقم.
8. اختر قسمًا، ثم موظفين اثنين، ونزّل Excel. **ترى** المختارين فقط، ومجموعهم وحدهم.
9. افتح ملف الموظف: **ترى** هذا الشهر في «الرواتب السابقة»، وداخلًا في مجموع السنة.
10. «التقارير» ← الرواتب ← Excel ← «حسب المكون». **ترى** أسماء عربية، بلا رموز إنجليزية.
11. بحساب `employee.demo`: **ترى** «قسائم راتبي» فقط، ولا يفتح لك تبويب راتب موظف آخر ولا الكشف.
12. أعد 1 و2 و7 من الجوال.

The builders attach one PDF of 60 invented employees to prove the repeated header and the page numbers (the demo company
may fit on one page).

## 9. Decisions
| # | Decision | Why |
|---|----------|-----|
| D1 | The month is always shown and never changed silently; a missing month is created only by a click | the Owner must know where a deduction lands |
| D2 | G2 is part of this slice, not backlog | entering from the employee's file makes a lost deduction likely, and it is money |
| D3 | Same two permissions as the payroll report | same data, same people |
| D4 | Typst PDF, not browser print | page numbers and repeated header are certain; same method as payslips |
| D5 | Signing only on a locked run; approved = review copy | **Owner question 1**, default as written |
| D6 | One paper per employee as an extra choice | **Owner question 2**, recommended yes; left out if he says no |
| D7 | History and totals = LOCKED only | the only final number; equals what the employee sees |
| D8 | Order by employee number everywhere, no subtotals per department | screen, PDF and Excel match line by line; a department has its own sheet |
