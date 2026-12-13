# 13 — Loans and custody: the whole life of a loan and of a custody item

> Card T-0154 (backend B1–B3, web W1–W2) · Status: DRAFT v1.0 for build (claude-ux, 2026-12-13) · Conventions,
> states, terms: README.md · Sources: migrations 0021 / 0022 / 0024, `backend/crates/{loans,custody,eos,payroll}`,
> contract `/v1/loans*`, `/v1/custody*`, web `modules/loans`, `modules/custody`, `eos/EosCustodySection`,
> knowledge/saudi-labor-rules.md R-DD-01…03, the private behaviour map (behaviour only). Our own design, wording and
> structure (CONSTRAINTS rule 20). **[A#]** assumption · **[D#]** decision for orch (§16) · «to confirm» = labour-law
> point for claude-research. Payroll confirmation and end-of-service confirmation stay manual.

## 0. What is there today, and what is missing (inventory 2026-12-13)
### 0.1 Loans
| Step | Today | Missing (this spec) |
|------|-------|---------------------|
| Request | `POST /v1/loans` (self or on behalf), kind LOAN / ADVANCE, 1 SAR–10 M SAR, 1–120 instalments, first month ≥ this month, live plan in the dialog; approval type `loan` (manager → HR admin) | eligibility / policy (service length, max amount, one active loan, exit date, instalment vs wage), server preview, other active loans in view, reason, withdraw from the loan page |
| Approval | generic approvals inbox | loan facts panel for the approver (wage, % of wage, other loans, service, exit date) |
| Payment to the employee | nothing: ACTIVE right after approval | «تسجيل الصرف» with date, method, reference (proof file after T-0111); no deduction before disbursement |
| Payroll deduction | due SCHEDULED instalments held by a calculated run within the Art. 93 budget, never split, the rest carried with `ART_93_HALF_WAGE_CAP`; lock → DEDUCTED | Art. 92 10 % per-deduction check «to confirm»; instalment states shown to the employee; notifications |
| Postpone / reschedule | impossible (DB trigger freezes terms) | postpone one instalment, reschedule the remainder (schedule versions) |
| Early settlement | HR only, whole free balance, no payment data | partial or full, by request or by HR, with date / method / reference |
| Close | COMPLETED via PAYROLL / EARLY_SETTLEMENT / EOS (no notice) | completion notice + «إفادة سداد» PDF |
| End of service | EOS deducts the free balance, shows the part in payroll, re-drafts on change (`LOANS_CHANGED`) | warning when the settlement can't cover the balance; balance shown on the exit clearance (spec 11 §8.2) |
| HR list | `/loans/manage` (menu needs `loans.loan.manage` → HR officers don't see it), totals per loaded page only, no CANCELLED tab | server totals, filters, export, profile tab «السلف», menu by `loans.loan.read` (company reach) |
| Mismatch | payslip PDF labels `SALARY_ADVANCE`, crate emits `ADVANCE_RECOVERY` | fix the label mapping (B1) |
### 0.2 Custody
| Step | Today | Missing (this spec) |
|------|-------|---------------------|
| Asset types | fixed list of 9 categories | company list of types with options (T-0157 leaves custom lists to this card) |
| Catalog | `/custody/assets` with hand-over / return / edit / retire per row | asset page with holder history; open-assignments list; maintenance state |
| Request | none (HR assigns directly) | employee «طلب عهدة» and «طلب إعادة عهدة» through approvals; list of pending / rejected requests |
| Hand-over | assignment OPEN, condition out, «signed paper form» flag, CUSTODY_ASSIGNED notice | expected return date, accessories list, the company's custody undertaking text, printable receipt |
| Receipt by employee | «استلمت العهدة» (`acknowledged_via EMPLOYEE`), daily CUSTODY_UNACKNOWLEDGED | «يوجد خلاف» (dispute with reason) instead of silence |
| Transfer | return then hand over again | one «نقل العهدة» action |
| Return | date + condition (LOST allowed); **a LOST item becomes AVAILABLE again** | LOST → asset retired / «مفقودة», DAMAGED → «في الصيانة»; return receipt; reminders before expected return |
| Loss / damage | nothing charged during employment; only charge / waive at exit | damage case: fault decision, amount, employee objection window, payroll deduction ≤ 5 days' wage a month (Art. 91) |
| Exit | EOS blocks sending while items are open unless charged / waived (`CUSTODY_OUTSTANDING`) | clearance strip (spec 11 §8.2), «إخلاء طرف العهد» PDF; `CustodyClearanceNotice` exists but is unused |

---

## LOANS

## 1. Loan stages (derived by the API, one vocabulary) **[D1]**
| Code | Arabic badge | Derived from | Next actor |
|------|--------------|--------------|-----------|
| L1 | بانتظار الاعتماد | `PENDING` | approvers |
| L2 | معتمدة · بانتظار الصرف | `ACTIVE` and `disbursed_at` null | finance / HR (spec 11 task) |
| L3 | قيد السداد | `ACTIVE`, disbursed, instalments left | payroll (automatic) |
| L4 | مسددة | `COMPLETED` (badge adds «عبر الرواتب / سداد مبكر / التسوية النهائية») | — |
| L5 | مرفوضة | `REJECTED` | — |
| L6 | ملغاة | `CANCELLED` | — |
Instalment states (shown in schedules): مجدول · في مسير قيد الاحتساب · مخصوم · مُرحَّل (حد نصف الأجر) · مؤجَّل إلى {month} ·
سُدّد مبكراً · سُدّد من التسوية النهائية · ملغى (إعادة جدولة).

## 2. My loans — `/loans/mine` (extends today's page)
```
┌ سلفي ───────────────────────────────────────────────── [ + طلب سلفة ] ┐
│ ┌ الرصيد المتبقي ─────────┐ ┌ القسط القادم ──────────┐                   │
│ │ 3,500.00 ر.س            │ │ 500.00 ر.س · راتب يناير │                   │
│ └─────────────────────────┘ └────────────────────────┘                   │
│ سلفة · 5,000.00 ر.س · 10 × 500.00   قيد السداد   ▓▓▓░░░░ 3/10   ›        │
│ سلفة راتب · 2,000.00 ر.س · 1 × 2,000   معتمدة · بانتظار الصرف       ›       │
└────────────────────────────────────────────────────────────────────────┘
```
| Control | Does | Who |
|---------|------|-----|
| [+ طلب سلفة] | §3; disabled-looking is not used — if not eligible the page shows the reason line `loans.elig.blocked` + the rule, and the button opens §3 in read-only "why not" mode | `loans.loan.request` |
| Summary tiles | total outstanding (sum of free + in-payroll), next instalment (amount + payroll month) | own |
| Row | kind · principal · plan · stage badge · progress «3/10» (text, not bar only) | → §5 |
States: skeleton · Empty `loans.mine.empty` + [طلب سلفة] (if eligible) · Error · Denied. Mobile 390: tiles stack; rows as cards.

## 3. Request a loan — page `/loans/new` (dialog today → page, because of the preview) **[D2]**
| Field | Choices / default | Rules |
|-------|-------------------|-------|
| الموظف | only when filing on behalf (`loans.loan.request_on_behalf`) | in reach |
| النوع * | سلفة (أقساط) · سلفة على الراتب (تُسترد من الراتب القادم، قسط واحد) | ADVANCE fixes instalments = 1 |
| المبلغ * | SAR, 2 decimals | policy min/max (§10); server 400 `amount` ABOVE_MAX / BELOW_MIN with the limit |
| طريقة التقسيط | (•) عدد الأقساط ⟨n⟩ · ( ) قسط شهري ⟨amount⟩ (computes n) | 1 – policy max |
| أول قسط من راتب * | month picker (Hijri · Gregorian label), default next payroll month | ≥ current open payroll month; ≤ month of the exit date if set |
| السبب | text 0–500 | stays under RLS; approvers see it; never in notifications |
| Eligibility panel (live, `POST /v1/loans/preview`) | ✓/✗ lines: مدة الخدمة {n} شهراً (الحد الأدنى {m}) · لا توجد سلفة قائمة (if one-active policy) · المبلغ ضمن الحد ({max}) · القسط {pct}% من الأجر (الحد {limit}%) «to confirm» · لا يوجد تاريخ انتهاء خدمة قبل آخر قسط | ✗ blocks submit with the line's reason; ⚠ warns only |
| Preview table | month (Hijri · Gregorian) · amount · balance after — last row takes the remainder | same maths as the server (`schedule.rs`) |
| Other active loans | each: kind, remaining, monthly instalment | shown to the employee and to the approver |
| Consent (only when the policy allows instalments above the limit **[A1]**) | ☐ «أوافق على خصم القسط من راتبي الشهري بالمبلغ المبين» | required then; stored with time |
Buttons: [إرسال الطلب] · [إلغاء]. After submit → §5 (stage L1) with toast `loans.request.sent`.
Errors: 400 per field (inline); 409 `NOT_ELIGIBLE` with reason codes → the panel lines. Mobile: preview collapses to
«10 أقساط × 500.00 ر.س · آخر قسط: راتب أكتوبر» + [عرض الجدول].

## 4. Approval and disbursement
### 4.1 Approver panel (inside 05 request detail, type `loan`)
Shows: employee · service length · monthly wage (only if the approver holds `payroll.run.read` **[D3]**, else the %
line alone) · amount · plan · instalment as % of wage · other active loans · exit date if set · eligibility warnings
from §3. Approve / Reject / Return stay the engine's buttons.
### 4.2 «تسجيل الصرف» (HR / finance) — on the loan page at stage L2, and from the spec 11 task
| Field | Rules |
|-------|-------|
| تاريخ الصرف * | ≤ today, ≥ approval date |
| طريقة الصرف * | تحويل بنكي · نقداً · شيك |
| رقم المرجع | LTR, 0–60 (required for bank transfer) |
| إثبات الدفع | file — after T-0111 **[D4]** |
| ملاحظة | 0–300 |
Confirm «سيُسجَّل صرف 5,000.00 ر.س لـ{employee}. لا يمكن تعديل الصرف بعد تسجيله». Sets `disbursed_at`, `disbursement_*`;
event `loan.disbursed` closes the spec 11 task by proof; employee notified `LOAN_DISBURSED`. Who: `loans.loan.disburse`.
**Rule:** a calculated payroll run does not hold instalments of a loan that is not disbursed; if the first month
passes before disbursement, the schedule shifts by whole months and the employee is told (`loans.shifted`). **[D5]**

## 5. Loan page — `/loans/:id` (employee and HR see the same page; actions differ)
```
┌ السلف › سلفة 5,000.00 ر.س  L-118 ─────────────────────────── [ إجراءات ▾ ] ┐
│ ● طلب ── ● اعتماد ── ● صرف ── ◉ سداد ── ○ مسددة                (stepper)      │
│ المسدَّد 1,500.00 · المتبقي 3,500.00 · القسط القادم 500.00 (راتب يناير)         │
├ الجدول ─────────────────────────────────────────────────────────────────────┤
│ 1  راتب أكتوبر 2026   500.00   مخصوم                                          │
│ 4  راتب يناير 2027    500.00   مجدول                                          │
│ 5  راتب فبراير 2027   500.00   مؤجَّل إلى راتب نوفمبر 2027                     │
├ الصرف: 03 أكتوبر 2026 · تحويل بنكي · ‎TRX-xxxx‎ ───────────────────────────────┤
├ المهام المرتبطة (spec 11 §9.2) · السجل الزمني ▾ ─────────────────────────────┤
└──────────────────────────────────────────────────────────────────────────────┘
```
| Action (menu) | Shown when | Who | Goes to |
|---------------|-----------|-----|---------|
| «سحب الطلب» | L1, own request | requester | confirm → cancels the approval request (existing cancel) → L6 |
| «عرض طلب الاعتماد» | L1 | reader | `/requests/{id}` |
| «تسجيل الصرف» | L2 | `loans.loan.disburse` | §4.2 |
| «طلب تأجيل قسط» / «تأجيل قسط» | L3, a SCHEDULED instalment not held by a run | employee (request) / `loans.loan.manage` (direct, reason) | §6.1 |
| «طلب إعادة جدولة» / «إعادة جدولة» | L3 | employee (request) / manage | §6.2 |
| «طلب سداد مبكر» / «تسجيل سداد مبكر» | L3 (free balance > 0) | employee (request) / manage | §6.3 |
| «كشف السلفة (PDF)» | any stage after L2 | reader | A4 statement; at L4 titled «إفادة سداد» |
| «إلغاء السلفة» | L2 only (not disbursed) | manage, reason | → L6; instalments CANCELLED |
Timeline: requested, each approval step, approved, disbursed, each instalment held / deducted / carried (with month
and reason), postponed, rescheduled (old → new plan), early payment, completed, EOS settlement.
Instalments «في مسير قيد الاحتساب» can't be postponed or settled (`loans.err.in_payroll`). States: Loading · Not found
(404 page, no hint) · Error · Denied. Mobile 390: stepper → «الخطوة 4 من 5: السداد»; schedule as a list; actions in a
sticky bottom sheet.

## 6. Changes while repaying
All three exist as **employee requests** (new approval type `loan_change`, one chain, default: HR admin) and as
**direct HR actions** (`loans.loan.manage`, reason 10–300, audited). Each shows "before → after" before confirming.
### 6.1 Postpone one instalment
Pick instalment(s) ▾ (only SCHEDULED, free) · reason. Effect: the instalment moves to the month after the current
last one; balance unchanged. Limit: `loans.max_postpones_per_year` (default 2) per loan per year; must end before the
exit date if set (else ✗ `loans.err.after_exit`).
### 6.2 Reschedule the remainder
New plan for the free balance: number of instalments or monthly amount · from month. Preview old vs new side by side.
Effect: free instalments → CANCELLED (reason RESCHEDULED), new ones appended as schedule version n+1; principal and
repaid unchanged; same eligibility checks as §3 (limit %, exit date). **[D6]**
### 6.3 Early settlement (full or partial)
| Field | Rules |
|-------|-------|
| المبلغ * | (•) كامل الرصيد غير المحتسب ({free}) · ( ) جزء ⟨amount⟩ ≥ one instalment, ≤ free balance |
| للجزء: أثره | (•) تقليل عدد الأقساط (default — the last instalments are settled first) · ( ) تخفيض قيمة القسط |
| تاريخ الدفع *, طريقة الدفع *, رقم المرجع | as §4.2 (HR records; employee request only states amount and intended date) |
| إثبات | after T-0111 |
Effect: settled instalments → SETTLED; COMPLETED via EARLY_SETTLEMENT when nothing is left. Instalments already in a
calculated run stay there (`left_in_payroll`, existing).
### 6.4 Automatic carry (existing, now visible)
When a run's budget can't hold an instalment, it is «مُرحَّل (حد نصف الأجر)» and the employee gets `LOAN_CARRIED`
once per month. Art. 92 per-deduction limit of 10 % for employer loans: «to confirm» whether it applies on top of
Art. 93 and how written consent changes it **[A1]** — until confirmed, the preview warns (⚠) and the run does not cap.

## 7. Close and end of service
- Last instalment deducted / settled → L4; employee notified `LOAN_COMPLETED`; «إفادة سداد» PDF available.
- Exit date set (EOS case or `end_date`): new loans blocked (`loans.elig.exit_date`); HR list flags «ينتهي قبل اكتمال
  السداد» when instalments fall after the last month.
- EOS settlement (existing): deducts the free balance; shows «في مسير قيد الاحتساب» separately. New: if the
  settlement's net would go below zero, the case shows «الرصيد الذي لا تغطيه التسوية: {amount}» and the remaining
  debt stays on the loan as «متبقٍ بعد التسوية» (recovery outside the system) — «to confirm» how far a settlement may be
  used against a loan **[A2]**. EOS confirmation stays manual.

## 8. HR loans list — `/loans/manage` (extends today's page)
```
┌ السلف ─────────────────────────────────────────────── [ + سلفة لموظف ] [ ⋮ ] ┐
│ [ القائمة 42 · 180,000.00 ] [ المتبقي 96,500.00 ] [ أقساط هذا الشهر 14,200.00 ]   │
│ [ بانتظار الصرف 3 ] [ مُرحَّلة 2 ] [ تنتهي بعد انتهاء الخدمة 1 ]                     │
│ ⟨ 🔍 موظف ⟩  المرحلة ▾  النوع ▾  الكيان ▾  الوحدة ▾  شهر أول قسط ▾                  │
│ الموظف       النوع   المبلغ      الخطة       المسدَّد   المتبقي   المرحلة      │
└──────────────────────────────────────────────────────────────────────────────┘
```
Totals come from `GET /v1/loans/summary` with the same filters (not from the loaded page). Tiles are filters.
Columns: employee · kind · principal · plan · repaid · outstanding · stage (+ warnings). Tabs replaced by the stage
filter (all six stages). ⋮: «تصدير CSV» (no reasons) · «تقرير السلف» (existing reports). Menu entry by
`loans.loan.read` with company reach (fixes today's `manage` gate). Employee profile tab «السلف» = this list for one
person + [سلفة لموظف]. Empty `loans.manage.empty`. Mobile: tiles scroll in their own labelled region; rows as cards.

## 9. Loan policy settings — spec 08 section «السلف» (keys owned by T-0157 marked †)
| Key | Default (= today's behaviour unless noted) | Note |
|-----|--------------------------------------------|------|
| loans.min_amount † | 1.00 | — |
| loans.max_amount † | 10,000,000.00 | fixed cap |
| loans.max_wage_multiple | off (e.g. 3 × monthly wage) | either or both |
| loans.max_installments † | 120 | — |
| loans.min_service_months † | 0 | eligibility |
| loans.one_active † | off | on = no new loan while one is L1–L3 |
| loans.max_installment_pct | 10 % warn only | «to confirm» [A1] |
| loans.block_on_probation | off | — |
| loans.max_postpones_per_year | 2 | §6.1 |
| loans.advance_enabled | on | hides «سلفة على الراتب» when off |
Changes apply to new requests only (`settings.new_only`).

---

## CUSTODY

## 10. Custody stages (one vocabulary)
Assignment: C1 «بانتظار تأكيد الاستلام» (OPEN, not acknowledged) · C2 «في عهدة الموظف» (acknowledged) · C3 «خلاف على
التسليم» (dispute open) · C4 «مطلوب إعادتها» (return requested / expected date ≤ 7 days) · C5 «أُعيدت» (RETURNED) ·
C6 «تالفة / مفقودة · بانتظار القرار» (damage case open) · C7 «أُغلقت بتحميل / إعفاء». Asset: متاحة · مسلَّمة · في الصيانة ·
مفقودة · مستبعدة.

## 11. Asset types — `/settings/custody-types` (spec 08 section «العهد») **[D7]**
Company list seeded from today's 9 categories. Per type: name ar/en · fields to show (رقم تسلسلي / لوحة / IMEI / رقم
بطاقة) · needs signed undertaking (switch) · default expected return (none / N months) · accessories checklist (e.g.
شاحن، حقيبة). Archiving a type keeps its assets. Who: `custody.asset.manage`.
Undertaking text: setting `custody.undertaking_text` (ar/en, company-written; a neutral seed text is given in §14 copy).

## 12. Catalog and asset page
- `/custody/assets` (existing) + type filter, «في الصيانة» / «مفقودة» tabs, search by code / serial (LTR).
- **New** asset page `/custody/assets/:id`: details · current holder + stage · holder history (from, to, condition out
  / in, notes) · damage cases · [تسليم] [نقل] [استلام] [إرسال للصيانة / إعادة من الصيانة] [استبعاد] per state.
- **New** open assignments `/custody/assignments`: filters stage C1–C6, type, entity, expected return; chips
  «بانتظار تأكيد الاستلام n» · «خلافات n» · «إعادة متأخرة n».
- **New** requests `/custody/requests`: every custody request **in any status** (pending, approved, rejected,
  cancelled), so nothing is invisible.

## 13. Requests by the employee
- «طلب عهدة» (approval type `custody_request`): type ▾ · reason 0–300 · needed from (date) · expected return (optional).
  After final approval → spec 11 task «تسليم عهدة» (proof: acknowledged assignment linked to the request).
- «طلب إعادة عهدة»: item ▾ (own open items) · proposed date · note. No approval by default (setting
  `custody.return_needs_approval` off) → spec 11 task «استلام عهدة» to the custody officer.
Both appear in «طلباتي» (spec 12 §8) and in `/custody/requests`.

## 14. Hand-over, receipt and dispute
**Hand-over (HR)** — dialog «تسليم عهدة» (extends AssignDialog): employee · asset (available of the type; from a request
pre-filled) · date · condition at hand-over · accessories ☑ · expected return (default from type) · note · «نموذج ورقي
موقّع» (existing path). Saves C1, notifies `CUSTODY_ASSIGNED`, prints «إيصال تسليم عهدة» (A4, QR with random id only).
**Receipt (employee)** — on `/custody/mine`, the home card and the notification:
```
┌ تأكيد استلام عهدة ─────────────────────────────────┐
│ حاسب محمول · ‎LAP-0042‎ · الحالة عند التسليم: جيدة    │
│ الملحقات: شاحن، حقيبة · تاريخ التسليم: 10 ديسمبر    │
│ ┌ تعهّد ────────────────────────────────────────┐ │
│ │ {custody.undertaking_text}                    │ │
│ └───────────────────────────────────────────────┘ │
│ ☐ اطّلعت على التعهّد وأقرّ باستلام العهدة بالحالة المذكورة │
│ [ تأكيد الاستلام ]   [ يوجد خلاف ]                    │
└───────────────────────────────────────────────────┘
```
[تأكيد الاستلام] needs the tick → C2 (`acknowledged_via EMPLOYEE`, time, undertaking version stored). [يوجد خلاف] →
reason ▾ (لم أستلمها · الحالة مختلفة · ملحقات ناقصة · أخرى) + text 0–300 → C3, HR notified `CUSTODY_DISPUTED`; HR resolves
by correcting the hand-over (condition / accessories) and asking again, or cancelling the assignment.

## 15. Transfer, return, reminders
- «نقل إلى موظف آخر» (HR): condition now · new holder · date → closes A's assignment (RETURNED, condition) and opens B's
  (C1). One audit event pair.
- «استلام العهدة» (HR, extends ReturnDialog): date · condition in (NEW…POOR / DAMAGED / LOST) · accessories returned ☑ ·
  note. GOOD-ish → C5, asset available. DAMAGED or LOST or missing accessories → C6 and §16 opens; LOST asset becomes
  «مفقودة» (not available — fixes today's behaviour) **[D8]**. Employee gets «إيصال إعادة عهدة».
- Reminders: 7 days and 1 day before expected return to the employee; overdue → custody officer (Today alert).

## 16. Damage or loss case
| Field | Rules |
|-------|-------|
| الوصف * | 10–1000, HR |
| التكلفة التقديرية * | SAR; hint = book value (never charged automatically) |
| القرار * | ( ) بخطأ الموظف — يُحمَّل ⟨amount⟩ ≤ cost · ( ) دون خطأ الموظف — لا تحميل · ( ) قيد التحقيق |
| طريقة الاسترداد | (•) من الراتب — حد أجر 5 أيام في الشهر (Art. 91, R-DD-03), الباقي يُرحَّل · ( ) دفعة مباشرة · ( ) من التسوية النهائية |
Charging notifies the employee `CUSTODY_CHARGED` with the amount and his right to object within 15 working days
(Art. 91 «to confirm» exact wording) via «اعتراض على التحميل» (text 1–1000) → HR answers (accept / reduce / reject,
reasons shown). Deduction starts in the first run after the objection window (or after the answer). Payroll line
`CUSTODY_DAMAGE`; Art. 93 budget applies. C7 when fully recovered or waived. **[D9]**

## 17. Exit clearance
EOS case (existing gate) + spec 11 plan line 1. New: the EOS custody section shows each open item with stage, book
value hint, open damage cases; [طباعة إخلاء طرف العهد] once nothing is open (all returned, charged or waived). Employee
sees on `/custody/mine` «لا توجد عهد بانتظار الإعادة» or the list to return before {last working day}.

## 18. My custody — `/custody/mine` (extends today's page)
Sections: «بانتظار تأكيدي» (receipt card §14) · «في عهدتي» (item, since, expected return, [طلب إعادة]) · «طلباتي» (custody
requests with status) · «السجل» (returned items with receipts). [+ طلب عهدة]. Empty `custody.mine.empty`.
Mobile-first, one primary action per card.

---

## 19. Copy (Arabic first)
| Key | Arabic | English |
|-----|--------|---------|
| loans.stage.l1 … l6 | بانتظار الاعتماد / معتمدة · بانتظار الصرف / قيد السداد / مسددة / مرفوضة / ملغاة | Awaiting approval / Approved · awaiting payment / Repaying / Repaid / Rejected / Cancelled |
| loans.inst.scheduled / in_run / deducted / carried / postponed / settled_early / settled_eos / cancelled | مجدول / في مسير قيد الاحتساب / مخصوم / مُرحَّل (حد نصف الأجر) / مؤجَّل إلى {month} / سُدّد مبكراً / سُدّد من التسوية النهائية / ملغى (إعادة جدولة) | Scheduled / In a run being calculated / Deducted / Carried (half-wage cap) / Postponed to {month} / Settled early / Settled at end of service / Cancelled (rescheduled) |
| loans.mine.title / empty | سلفي / لا توجد لديك سلف. | My loans / You have no loans. |
| loans.tile.outstanding / next | الرصيد المتبقي / القسط القادم: {amount} · راتب {month} | Remaining balance / Next instalment: {amount} · {month} pay |
| loans.request | طلب سلفة | Request a loan |
| loans.kind.loan / advance | سلفة (أقساط) / سلفة على الراتب | Loan (instalments) / Salary advance |
| loans.field.amount / plan.count / plan.monthly / first_month / reason | المبلغ / عدد الأقساط / قسط شهري / أول قسط من راتب / السبب | Amount / Number of instalments / Monthly instalment / First instalment from / Reason |
| loans.elig.title | الأهلية | Eligibility |
| loans.elig.service | مدة الخدمة {n} شهراً (الحد الأدنى {min}) | Service {n} months (minimum {min}) |
| loans.elig.one_active | لا توجد سلفة قائمة | No open loan |
| loans.elig.max | المبلغ ضمن الحد ({max}) | Amount within the limit ({max}) |
| loans.elig.pct | القسط {pct}% من الأجر الشهري (الحد {limit}%) | Instalment is {pct}% of monthly wage (limit {limit}%) |
| loans.elig.exit_date | لا يمكن طلب سلفة بعد تحديد تاريخ انتهاء الخدمة. | A loan can't be requested once an end-of-service date is set. |
| loans.elig.blocked | لا يمكنك طلب سلفة الآن: {reason} | You can't request a loan now: {reason} |
| loans.preview.title | جدول الأقساط المتوقع | Expected instalment schedule |
| loans.preview.summary | {n, plural, one {قسط واحد} two {قسطان} few {# أقساط} many {# قسطاً} other {# قسط}} × {amount} · آخر قسط: راتب {month} | {n, plural, one {# instalment} other {# instalments}} × {amount} · last: {month} pay |
| loans.other_active | سلف أخرى قائمة | Other open loans |
| loans.consent | أوافق على خصم القسط من راتبي الشهري بالمبلغ المبين. | I agree to the instalment being deducted from my monthly pay as shown. |
| loans.request.sent | أُرسل طلب السلفة للاعتماد. | Your loan request was sent for approval. |
| loans.disburse | تسجيل الصرف | Record payment |
| loans.disburse.confirm | سيُسجَّل صرف {amount} لـ{employee}. لا يمكن تعديل الصرف بعد تسجيله. | A payment of {amount} to {employee} will be recorded. It can't be edited afterwards. |
| loans.method.bank / cash / cheque | تحويل بنكي / نقداً / شيك | Bank transfer / Cash / Cheque |
| loans.shifted | لم تُصرف السلفة قبل موعد أول قسط، فتأخر الجدول {n, plural, one {شهراً واحداً} two {شهرين} few {# أشهر} many {# شهراً} other {# شهر}}. | The loan wasn't paid before the first instalment, so the schedule moved by {n, plural, one {# month} other {# months}}. |
| loans.postpone / reschedule / settle | تأجيل قسط / إعادة جدولة / سداد مبكر | Postpone an instalment / Reschedule / Early settlement |
| loans.req.postpone / reschedule / settle | طلب تأجيل قسط / طلب إعادة جدولة / طلب سداد مبكر | Request to postpone / Request to reschedule / Request early settlement |
| loans.before_after | قبل التعديل / بعد التعديل | Before / After |
| loans.partial.effect.fewer / smaller | تقليل عدد الأقساط / تخفيض قيمة القسط | Fewer instalments / Smaller instalments |
| loans.err.in_payroll | هذا القسط في مسير قيد الاحتساب ولا يمكن تعديله الآن. | This instalment is in a payroll being calculated and can't be changed now. |
| loans.err.after_exit | لا يمكن أن يقع قسط بعد تاريخ انتهاء الخدمة. | No instalment may fall after the end-of-service date. |
| loans.err.postpone_limit | بلغت هذه السلفة حد التأجيل لهذا العام ({max}). | This loan reached this year's postponement limit ({max}). |
| loans.statement / paid_off | كشف السلفة / إفادة سداد | Loan statement / Repayment certificate |
| loans.eos.uncovered | الرصيد الذي لا تغطيه التسوية: {amount} | Balance not covered by the settlement: {amount} |
| loans.flag.after_exit | ينتهي السداد بعد انتهاء الخدمة | Repayment ends after the service ends |
| loans.manage.empty | لا توجد سلف تطابق التصفية. | No loans match the filters. |
| loans.tile.total / outstanding / this_month / awaiting / carried | القائمة / المتبقي / أقساط هذا الشهر / بانتظار الصرف / مُرحَّلة | Open / Outstanding / This month's instalments / Awaiting payment / Carried |
| notif.loan_disbursed / carried / completed / change_decided | صُرفت سلفتك. / رُحّل قسط سلفتك لشهر لاحق. / اكتمل سداد سلفتك. / صدر قرار في طلب تعديل سلفتك. | Your loan was paid out. / A loan instalment was carried to a later month. / Your loan is fully repaid. / A decision was made on your loan change request. |
| custody.stage.c1 … c7 | بانتظار تأكيد الاستلام / في عهدة الموظف / خلاف على التسليم / مطلوب إعادتها / أُعيدت / تالفة أو مفقودة · بانتظار القرار / أُغلقت بتحميل أو إعفاء | Awaiting receipt / Held by employee / Hand-over disputed / Return due / Returned / Damaged or lost · pending decision / Closed (charged or waived) |
| custody.asset.available / assigned / maintenance / lost / retired | متاحة / مسلَّمة / في الصيانة / مفقودة / مستبعدة | Available / Assigned / In maintenance / Lost / Retired |
| custody.request / return_request | طلب عهدة / طلب إعادة عهدة | Request an item / Request a return |
| custody.handover / transfer / receive | تسليم عهدة / نقل إلى موظف آخر / استلام العهدة | Hand over / Transfer to another employee / Receive back |
| custody.receipt.title | تأكيد استلام عهدة | Confirm receipt |
| custody.receipt.check | اطّلعت على التعهّد وأقرّ باستلام العهدة بالحالة المذكورة. | I have read the undertaking and confirm I received the item in the stated condition. |
| custody.receipt.confirm / dispute | تأكيد الاستلام / يوجد خلاف | Confirm receipt / Report a problem |
| custody.dispute.reason.* | لم أستلمها / الحالة مختلفة / ملحقات ناقصة / أخرى | Not received / Condition differs / Missing accessories / Other |
| custody.undertaking.seed | أتعهّد بالمحافظة على العهدة واستخدامها لأغراض العمل، وإعادتها عند الطلب أو عند انتهاء الخدمة بالحالة التي استلمتها بها مع مراعاة الاستهلاك المعتاد. | I undertake to look after this item, use it for work, and return it on request or at the end of service in the condition received, allowing for normal wear. |
| custody.print.handover / return / clearance | إيصال تسليم عهدة / إيصال إعادة عهدة / إخلاء طرف العهد | Hand-over receipt / Return receipt / Custody clearance |
| custody.damage.title | تلف أو فقد | Damage or loss |
| custody.damage.fault / no_fault / investigating | بخطأ الموظف / دون خطأ الموظف / قيد التحقيق | Employee at fault / Not the employee's fault / Under investigation |
| custody.damage.recover.payroll | من الراتب (بحد أقصى أجر 5 أيام في الشهر) | From pay (at most 5 days' wage a month) |
| custody.damage.recover.direct / eos | دفعة مباشرة / من التسوية النهائية | Direct payment / From the final settlement |
| custody.damage.object | اعتراض على التحميل | Object to the charge |
| custody.mine.empty | لا توجد عهد مسجّلة عليك. | No items are registered to you. |
| custody.mine.clear | لا توجد عهد بانتظار الإعادة. | No items left to return. |
| notif.custody_disputed / return_due / charged / objection_decided | أُبلغ عن خلاف على تسليم عهدة. / اقترب موعد إعادة عهدة. / حُمّل عليك مبلغ عن عهدة تالفة أو مفقودة. / صدر الرد على اعتراضك على تحميل العهدة. | A custody hand-over was disputed. / A custody return date is near. / You were charged for a damaged or lost item. / Your objection to a custody charge was answered. |
Notifications carry no amounts or item names beyond the recipient's own view (amount shown in-app only).

## 20. Data, API and permissions (contract first)
### 20.1 Loans — changes
| Change | Detail |
|--------|--------|
| `loans` columns | `disbursed_at`, `disbursement_method`, `disbursement_ref`, `disbursed_by`, `reason` (≤500, RLS, never logged), `consent_at`, `schedule_version` |
| `loan_installments` | `schedule_version`, `postponed_from_month`, `cancel_reason` (`RESCHEDULED`); trigger relaxed only for: SCHEDULED + free → CANCELLED(RESCHEDULED) and append rows of version n+1; `due_month` change only via postpone function (audited) |
| `loan_payments` (new) | early payments: amount, paid_on, method, ref, recorded_by, settled instalment ids |
| `loan_change_requests` (new) | kind POSTPONE / RESCHEDULE / SETTLE, payload, approval_request_id, status; approval type `loan_change` |
| API | `POST /v1/loans/preview` (eligibility + schedule, no write) · `GET /v1/loans/summary` (totals by filter) · `POST /v1/loans/{id}/disburse` · `POST /v1/loans/{id}/postpone` · `POST /v1/loans/{id}/reschedule` (+ `/preview`) · `POST /v1/loans/{id}/settle` extended `{amount?, effect, paid_on, method, ref}` · `POST /v1/loans/{id}/cancel` (L2) · `POST /v1/loans/{id}/change-requests` · `GET /v1/loans/{id}/timeline` · `GET /v1/loans/{id}/statement.pdf` · list filters `stage, kind, legal_entity_id, org_unit_id, first_month` and derived `stage` per item |
| Payroll | skip instalments of not-disbursed loans; `LOAN_CARRIED` notice; label fix `ADVANCE_RECOVERY` |
| Events (for spec 11) | `loan.disbursed`, `loan.completed`, `loan.change.decided` |
| Permissions | new `loans.loan.disburse` «تسجيل صرف السلف» (HR admin + finance custom role); `loans.loan.manage` label «تعديل السلف وتسجيل السداد المبكر»; menu by `loans.loan.read` company reach |
| Loans from before the payout step (T-0163, built) | Every loan row written before migration 0036 — ACTIVE **and still PENDING** — counts as paid out (`payout_required = false`): once approved it is REPAYING at once and payroll deducts it as before T-0154; no payment record can be written for it (DB trigger). Only loans requested after 0036 wait at L2. Guard: upgrade test with the amounts to the halala. |
| End of service (T-0163, built) | Settlement adds `loan_covered` and `loan_uncovered` (information only: covered + uncovered = `loan_deduction`, uncovered = the negative net capped at the loan deduction). No amount changes; confirmation stays manual. |
### 20.2 Custody — changes
| Change | Detail |
|--------|--------|
| `custody_types` (new) | company list replacing the fixed `category` check (migrate the 9 codes as seeded rows), options of §11 |
| `custody_assets.status` | + `MAINTENANCE`, `LOST` |
| `custody_assignments` | `expected_return_on`, `accessories` (codes), `undertaking_version`, `request_id`, dispute fields (`disputed_at`, `dispute_reason`, `dispute_note`, `dispute_resolved_at`) |
| `custody_requests` (new) | kind ISSUE / RETURN, type_id, asset_id, dates, reason, approval_request_id, status; approval type `custody_request` |
| `custody_damage_cases` (new) | assignment_id, description, cost, decision, charge, recovery method, objection text / answer, status; payroll line `CUSTODY_DAMAGE` capped 5 days' wage a month |
| API | `/v1/custody/types` CRUD · `GET /v1/custody/assets/{id}/history` · `POST …/assets/{id}/maintenance` (in/out) · `GET /v1/custody/assignments` filters `stage, expected_before` · `POST …/assignments/{id}/dispute` · `POST …/assignments/{id}/transfer` · `/v1/custody/requests` (list any status, create, get) · `/v1/custody/damage-cases` (create, decide, object, answer) · `GET …/assignments/{id}/receipt.pdf`, `GET /v1/custody/employees/{id}/clearance.pdf` |
| Events (for spec 11) | `custody.assignment.acknowledged`, `custody.assignment.returned`, `custody.request.decided`, `custody.damage.decided` |
| Permissions | `custody.request.submit` (all, self) · `custody.damage.manage` «تحميل تلف العهد» (HR admin) · existing `asset.*` / `assignment.*` unchanged |
All new tables: `tenant_id`, RLS, isolation tests; reasons and notes never logged.

## 21. Decisions for claude-orch to check
| # | Decision | Why |
|---|----------|-----|
| D1 | One derived stage per loan (L1–L6) and per assignment (C1–C7), computed by the API | Employee, HR and payroll speak the same words |
| D2 | Loan request moves from a dialog to a page with a live server preview and eligibility lines | The preview and the "why not" need room; same rules as the server |
| D3 | Approver sees the wage only with payroll read; otherwise only the % of wage | Wages are sensitive |
| D4 | Payment proof file after T-0111; method + reference now | No safe upload yet |
| D5 | No instalment is held by payroll before the loan is paid out; the schedule shifts by whole months and the employee is told | Never deduct money the employee did not receive |
| D6 | Reschedule = cancel the free instalments and append a new schedule version; history is kept | Today's trigger forbids changes; versions keep the audit trail |
| D7 | Company-configurable custody types, seeded from today's 9 | Companies hold different items (fuel cards, tools…) |
| D8 | A LOST item becomes «مفقودة», not available | Today it returns to the pool as if it existed |
| D9 | Damage charges during employment via payroll capped at 5 days' wage a month, after an objection window | Art. 91; today charging is only possible at exit |
| D10 | Custody return needs no approval by default (setting) | Returning company property should be easy |

## 22. Assumptions and points to confirm
- **[A1]** Art. 92: employer-loan deduction limited to 10 % of the wage per deduction — whether written consent at
  request time allows more, and how it combines with Art. 93's 50 % cap — «to confirm» (claude-research). Default:
  warn in the preview, no hard block, run cap unchanged (today's behaviour).
- **[A2]** How much of an end-of-service settlement may be used against a loan, and what happens to an uncovered
  balance — «to confirm». Default: deduct up to the settlement net; show the rest; no automatic action.
- Art. 91 objection window (15 working days) and the 5-days-per-month cap for damage — «to confirm» wording before
  the copy ships (R-DD-03 HIGH confidence).
- Probation: whether a loan may be refused during probation is company policy (setting, off by default).

## 23. Acceptance checks (with test ideas)
1. Preview equals the server schedule for 5,000 / 7 (last instalment takes the remainder); ✗ lines block submit with
   the same reason codes the API returns (contract test + web test).
2. Policy `one_active` on: second request → 409 NOT_ELIGIBLE `ONE_ACTIVE`; off: allowed (default = today).
3. Approved, not disbursed, run calculated → no loan line; disbursed after the first month → schedule shifted, employee
   notified; spec 11 task closed by `loan.disbursed`.
4. Postpone instalment 5 → moves after the last; third postpone in a year → `loans.err.postpone_limit`; instalment in
   a calculated run → `loans.err.in_payroll`.
5. Reschedule 3,500 from 7 × 500 to 5 × 700: old free rows CANCELLED(RESCHEDULED), new version rows, totals unchanged,
   timeline shows old → new.
6. Partial early settlement 1,000 with «fewer instalments» settles the last two; with «smaller» reduces each; payment
   record stored with method + ref; full settlement completes via EARLY_SETTLEMENT.
7. HR list totals equal the sum over all matching loans (not the page); HR officer with company read sees the menu.
8. EOS with balance above net → «الرصيد الذي لا تغطيه التسوية» shown; confirmation stays a manual click.
9. Custody: hand-over → employee confirms with the tick (undertaking version stored) → C2; dispute → C3 + HR notice.
10. Return LOST → asset «مفقودة», damage case opens; fault charge 1,200 with daily wage 150 → 750 per month max
    (5 days) after the objection window; objection answered → reduced amount refunded/adjusted.
11. Custody request rejected is still listed in `/custody/requests` with status; transfer A → B leaves two history rows.
12. Isolation for every new table; reasons/notes never in logs or notifications; 390 px, Arabic + English, Hijri ·
    Gregorian months, amounts with 2 decimals and «ر.س» isolated, codes LTR.
