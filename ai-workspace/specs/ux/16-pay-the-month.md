# 16 — Paying the month: who was paid, who is still due, proof of receipt

> Card T-0150, part 0 · Status: READY TO BUILD, slice by slice (claude-ux, 2026-12-17) · Conventions, states, terms and
> accessibility baseline: README.md · Read on `origin/main` `49c93325` and the open branches of T-0201, T-0202 and
> T-0203 slice 1 (code reading, nothing was run). Names and amounts are invented. **[D#]** = decision (§14).

> **Changed on 2026-12-17 (T-0229, `knowledge/saudi-labor-rules.md` §14, rows 7a and 7c). Where the text below differs, this counts:**
> - **No hold.** Holding back a wage without a judicial instrument is a listed violation with a fine per worker (R-WPS-09). Everything about
>   `HELD` is struck: the status, moves 16 and 17, "on hold" in the sums, §9.8 "Hold", `…/payments/hold` and `…/release`, the texts `hold.*`, and L4 is answered
>   with no. A salary that is not paid stays "still due".
> - **Methods.** Wages go through the bank (R-WPS-02). CASH is offered only when the company has recorded the minister's exemption (number and date);
>   CHEQUE is not offered. The server's `methods` says which. Payments recorded before stay readable. This answers L1 and O2.

## 0. النتيجة بكلام صاحب المشروع
1. بعد قفل المسير تفتح «صرف الرواتب» فترى رقمين قبل كل شيء: **كم صُرف، وكم باقٍ ولمن**.
2. تحدد من دفعت لهم اليوم وتضغط «سجّل الصرف». ومن لم تحدده يبقى اسمه في «لم يُصرف» حتى يُدفع له.
3. من نُسي: تدفع له وحده في أي وقت، أو تضع راتبه مع الراتب القادم في سطر مستقل.
4. الموظف يؤكد من جواله «استلمت»، أو يقول «لم أستلم» فيظهر اسمه عندك في الأعلى.
5. لا يُصرف مبلغ مرتين: إذا سجّله غيرك قبلك، يقول لك النظام من سجّله ومتى.

The system **records** payments. It never moves money, and every screen that records says so.

## 1. The idea in five rules
Everything below follows from these. If a case is not described, apply them.

1. **The amount is the locked net pay, whole.** One payslip of a LOCKED run with net > 0 is one amount. It is never split, changed or recalculated here.
2. **Every amount is in exactly one place** at any moment: still due, on a list, handed over, on hold, or going with a later salary.
3. **Still due is the absence of a place.** Nobody has to put a person there, so nobody can be forgotten: whoever has no place is due.
4. **Nothing about payment starts before the lock** [D1]. Before it, amounts can still change.
5. **Payment never writes into a run or a payslip.** It lives in its own tables. Nothing is deleted: a wrong step is closed with a reason and stays in the history.

## 2. What exists and is reused
| Need | Exists | This spec |
|------|--------|-----------|
| Frozen amount | LOCKED run and payslips, triggers of 0020 | read only |
| Choosing people, filters, sums | table of the run: boxes, selection bar (`RunSelection.tsx`), filters of T-0201 (PR #493) | same parts on the payments page |
| One person | panel `EmployeePayPanel.tsx`, page `PayslipPage.tsx` | one block «الصرف» in both |
| Date, method, reference, "record only" wording | loans: payout dialog, `check_payment`, reference required for a bank transfer, `OWN_LOAN`, corrections with reason (0036, 0047) | same fields, limits and order |
| Paper to sign | `/payroll/runs/{id}/handover`, also for chosen people, one page each | opened for the people selected here |
| Employee's own payslips | `/me/payslips` | status and answer |
| Bank file | `wps.rs`, with reasons for who is left out | leaves out who must not be paid again (§8) |
| Faults before the run | `GET /v1/payroll/months/check` (T-0202, PR #485) | slice 6 uses this same check |
| A save sent twice | `idempotency_key`, `entries/bulk` derives one key per employee | same method |
| Notices and tasks | `alerts` kinds; task `tasks.auto.payroll_pay` closes on LOCKED and no code fires it today | new kinds; the task fires on lock and closes when nobody is open |

## 3. Statuses
### 3.1 One person, one amount
| Code | Arabic | English | Meaning | Counted in |
|------|--------|---------|---------|-----------|
| `NOTHING_TO_PAY` | لا مبلغ للصرف | Nothing to pay | net is zero or below | nowhere (§7) |
| `DUE` | لم يُصرف | Not paid yet | no place. After a returned transfer it also carries the date of the return | Still due |
| `ON_LIST` | في قائمة {date} | On the list of {date} | on a list that can still change | Still due |
| `PREPARED` | جاهز للتسليم | Ready to hand over | his list is closed, the money not yet handed over | Still due |
| `HANDED_OVER` | صُرف | Paid | HR says the money was given or sent | Paid |
| `RECEIVED` | صُرف وتأكد الاستلام | Paid, receipt confirmed | the employee confirmed, or HR recorded the signed sheet. The screen always says which | Paid |
| `NOT_RECEIVED` | يقول: لم أستلم | Says not received | the employee denied it | Says not received |
| ~~`HELD`~~ struck | موقوف | On hold | HR keeps it back, with reason and review date | On hold |
| `CARRIED` | مع راتب {month} | With the salary of {month} | it will be, or was, paid together with a later salary | With a later salary |

The status is derived by the server; the client never works it out. `PREPARED` = `ON_LIST` whose list has `prepared_at`.

### 3.2 The month
| Code | When | Arabic | English |
|------|------|--------|---------|
| `NOT_TRACKED` | the run was locked before this function existed | لا يوجد سجل صرف لهذا الشهر | No payment record for this month |
| `NOT_STARTED` | nobody paid yet | لم يبدأ الصرف | Payment not started |
| `PARTLY` | some paid, something open | صُرف لبعضهم | Partly paid |
| `DONE` | nobody is due, on hold or "not received" | اكتمل الصرف | Payment complete |

- Employees who have not answered do **not** keep the month open; their number is shown [D2].
- `DONE` is calculated, never pressed. It returns to `PARTLY` if a transfer comes back.
- The run itself stays LOCKED: this is a sixth step in the step bar, not a new run status.
- **Old months** [D3]: `payments_tracked` is false for existing runs and is set to true by the lock. Otherwise the first day would show hundreds of people "not paid" who were paid long ago. An old month shows the sentence above, no tiles and no buttons.

## 4. Allowed moves
R = `payroll.run.manage`, today's right; keep it behind one constant so T-0181 can split it. Reading = `payroll.run.read`.
"Own" = the row is his own salary. Any move not in this table is refused.

| # | From → to | Who | Conditions | Slice |
|---|-----------|-----|-----------|-------|
| 1 | `DUE` → `HANDED_OVER` | R, not own | date, method, reference (§5.1). This is "pay alone" and also "pay these 40" | 1 |
| 2 | `HANDED_OVER` / `NOT_RECEIVED` → where it was before | R, not own | reason 10–300. "Before" = `DUE`, `PREPARED` or `CARRIED` | 1 |
| 3 | `HANDED_OVER` → `RECEIVED` | the employee himself | one press. `receipt_via = EMPLOYEE` | 2 |
| 4 | `HANDED_OVER` → `RECEIVED` | R, not own | date on the signed sheet. `receipt_via = SIGNED_SHEET` | 2 |
| 5 | `HANDED_OVER` / `RECEIVED` (signed sheet) → `NOT_RECEIVED` | the employee himself | note 0–300 optional. The sheet stays in the history | 2 |
| 6 | `NOT_RECEIVED` → `RECEIVED` | the employee himself, or R with a sheet signed **on or after** the day he denied it | HR cannot overrule him with an older sheet, also not after undoing the payment and recording it again | 2 |
| 7 | `RECEIVED` (signed sheet) → where it was before the sheet | R, not own | reason 10–300. `NOT_RECEIVED` when he had said so | 2 |
| 8 | `DUE` → `CARRIED` | R, not own | §6 | 3 |
| 9 | `CARRIED` → `DUE` | R, not own; or the system when he is not in that run | by R: only while that run is DRAFT or CALCULATED, or does not exist | 3 |
| 10 | `CARRIED` → `HANDED_OVER` / `ON_LIST` / `HELD` | R, not own | once the run it goes with is LOCKED. Its "home" stays that run | 3, 4, 5 |
| 11 | `CARRIED` → `CARRIED` with a later run | R, not own | once its run is LOCKED; same rules as 8 | 3 |
| 12 | `DUE` → `ON_LIST` → `DUE` | R | list open | 4 |
| 13 | list open → prepared → open again | R | prepared: at least 1 person. Open again: nobody on it paid, reason | 4 |
| 14 | `PREPARED` → `HANDED_OVER` | R, not own | as 1; all or part of the list | 4 |
| 15 | `PREPARED` → `DUE` (taken off) | R | reason 10–300 | 4 |
| ~~16~~ struck | `DUE` / `ON_LIST` / `PREPARED` → `HELD` | R, not own | reason 10–300, review date; taken off his list in the same step | 5 |
| ~~17~~ struck | `HELD` → `DUE` (or `CARRIED` at its home) | R, not own | reason 10–300. Never by itself | 5 |
| 18 | `HANDED_OVER` / `RECEIVED` / `NOT_RECEIVED` → `DUE` (or `CARRIED` at its home), marked returned | R, not own | method BANK_TRANSFER only; date of return; reason 10–300 | 5 |

Consequences worth reading twice:
- The employee's own "received" is never removed by HR. Only a returned transfer (18) ends it, and he is told.
- Silence is never turned into "received".
- A signed sheet never silences the employee (decision of claude-orch, 2026-12-17): he is told that HR recorded one, and he may still say "not received". The salary then counts as not received until HR settles it with him.
- Own salary: he may be **on** a list with others, but somebody else records his payment. The same rule as for loans.

### 4.1 Refusals and their sentences
Errors use the existing format: HTTP status, `field`, `code`. A bulk call is **all or nothing**: the details name each person (`payslips[n]`), nothing is saved, and the choice on the screen stays.

| HTTP, code | Arabic | English |
|-----------|--------|---------|
| 409 `RUN_NOT_LOCKED` | لا يُسجَّل الصرف قبل قفل المسير، لأن المبالغ قد تتغير. | Payments can be recorded only after the run is locked, because amounts may still change. |
| 409 `NOT_TRACKED` | أُقفل هذا الشهر قبل إضافة سجل الصرف، ولا يُسجَّل فيه صرف. | This month was locked before payment records existed, so nothing can be recorded in it. |
| 409 `ALREADY_PAID` | لم يُحفظ شيء. صرف {name} مسجّل بتاريخ {paid_on}، سجّله {by} في {at}. | Nothing was saved. The payment to {name} is already recorded for {paid_on}, by {by} on {at}. |
| 409 `ON_LIST` | {name} في قائمة {date}. سجّل صرفه من القائمة، أو أخرجه منها أولًا. | {name} is on the list of {date}. Record the payment there, or take the name off first. |
| 409 `LIST_OPEN` | القائمة ما زالت مفتوحة. اضغط «القائمة جاهزة» أولًا. | The list is still open. Press "List is ready" first. |
| 409 `HELD` | راتب {name} موقوف. ارفع الإيقاف أولًا. | The salary of {name} is on hold. Release it first. |
| 409 `CARRIED` | راتب {name} سيُصرف مع راتب {month}. تراجع عن ذلك أولًا إن أردت صرفه الآن. | The salary of {name} goes with the salary of {month}. Undo that first to pay it now. |
| 409 `NOTHING_TO_PAY` | صافي {name} صفر أو أقل، فلا مبلغ لصرفه. | The net pay of {name} is zero or below, so there is nothing to pay. |
| 409 `STALE` | تغيّرت حالة {name} بعد أن فتحت الصفحة. لم يُحفظ شيء، وهذه الحالة الآن: {status}. | The status of {name} changed after you opened the page. Nothing was saved. It is now: {status}. |
| 409 `RECEIVED_BY_EMPLOYEE` | أكّد {name} الاستلام بنفسه في {at}، فلا يُلغى هذا التسجيل. إن رجعت الحوالة فسجّل رجوعها. | {name} confirmed receipt on {at}, so this record can't be undone. If the transfer came back, record the return. |
| 400 `OWN_SALARY` | لا يسجّل أحد راتبه بنفسه. يسجّله شخص آخر يملك صلاحية الرواتب. | Nobody records their own salary. Another person with the payroll right does it. |
| 400 `FUTURE_DATE` | سجّل الصرف بعد أن يتم، لا قبله. | Record a payment after it was made, not before. |
| 400 `DATE_BEFORE_MONTH` | التاريخ قبل بداية شهر الراتب. | The date is before the month of the salary. |
| 400 `REFERENCE_REQUIRED` | اكتب رقم الحوالة أو الشيك. | Enter the transfer or cheque number. |
| 400 `METHOD_REASON_REQUIRED` | اكتب لماذا لم يُصرف عن طريق البنك. | Say why it was not paid through a bank. |
| 400 `SHEET_BEFORE_DENIAL` | قال {name} في {at} إنه لم يستلم. يلزم كشف موقّع في ذلك اليوم أو بعده. | {name} said on {at} that nothing was received. A sheet signed that day or later is needed. |
| 409 `NO_OPEN_RUN` | راتب {month} أُرسل للاعتماد أو أُقفل، ولا يقبل إضافة. اصرف هذا المبلغ وحده الآن. | The salary of {month} was sent for approval or locked. Pay this amount on its own now. |
| 409 `CARRY_FIXED` | راتب {month} أُرسل للاعتماد أو أُقفل، فلا يُتراجع عن هذا. يُصرف المبلغ معه. | The salary of {month} was sent for approval or locked, so this can't be taken back. The amount is paid with it. |
| 409 `LEAVES_BEFORE` | آخر يوم عمل لـ {name} هو {date}، فلا راتب قادم له. اصرف المبلغ وحده. | The last working day of {name} is {date}, so there is no next salary. Pay the amount on its own. |
| 409 `LIST_EMPTY` · `LIST_STARTED` | أضف موظفًا واحدًا على الأقل. · صُرف لبعض من في القائمة، فلا تُفتح من جديد. | Add at least one employee. · Some people on the list were paid, so it can't be reopened. |
| 409 `BANK_CHANGED` | تغيّر الحساب البنكي لـ {name} بعد اعتماد المسير. يراجعه شخص آخر قبل التحويل. | The bank account of {name} changed after the run was approved. Another person must check it before the transfer. |
| 409 `KEY_REUSED` | existing text `saved` / `lost` family | existing |

Another company's ids, or an employee outside the run: 404 / `NOT_IN_RUN`, as today.

### 4.2 Two people at the same time
| A and B do | Result |
|-----------|--------|
| both record the same person | the first is stored; the second gets `ALREADY_PAID` with the name and time of the first |
| A records 40 people, B had recorded one of them | nothing of A is saved. The dialog stays open with its values, names that person and offers **[سجّل الباقين (39) / Record the other 39]** |
| the same save is sent twice (bad connection, double press) | same key: the stored answer, one record |
| A records, B holds or carries over | first one wins; the second gets `ALREADY_PAID`, `HELD` or `CARRIED` |
| HR undoes while the employee confirms | employee first: HR gets `RECEIVED_BY_EMPLOYEE`. HR first: he reads `me.gone` |
| A carries over while B sends that next run for approval | carry first: it is in the run. Send first: `NO_OPEN_RUN` |
| A takes a carried salary back while B sends that run | taken back first: due again. Send first: `CARRY_FIXED` |
| the page is simply old | every change sends `expected_version` per amount; different → `STALE`, the row is read again and focus goes to it |

Locking order for the server: the locked runs of the payslips in the order of their months, then the open runs it could go with (only moves 8, 9, 11). The partial unique key (§10) is the second layer: a key violation is answered as 409, never 500.

## 5. Recording and proof
### 5.1 Record a payment (moves 1, 10, 14)
| Field | Rules |
|-------|-------|
| Date * | ≤ today in Riyadh, ≥ first day of the salary month. Earlier than the lock: allowed with the hint `pay.beforeLock` |
| Method * | BANK_TRANSFER (default) · CASH · CHEQUE, the values of loans |
| Reference | 1–60, required for transfer and cheque. One reference for everyone in this save: the bank's batch number is enough |
| Reason | 10–300, required for cash and cheque (L1). HR only |
| Note | 0–300, HR only |

One save = one date, one method, one reference, 1–500 people. People paid in cash are a second save. To correct a date or reference: undo and record again; the history keeps both. No edit in place [D4].

### 5.2 The three steps
1. **Prepared** — the list is closed (slice 4). Paying directly from "still due" skips this step, and the history says "recorded directly", never "prepared".
2. **Handed over** — who recorded it, date, method, reference. For a bank transfer the reference is the proof that it was sent.
3. **Received** — by the employee himself, or by HR from the signed sheet. Always shown apart: «أكّده الموظف في …» / «سجّله {name} من كشف موقّع بتاريخ …».

### 5.3 The employee's answer
- Asked once, when `HANDED_OVER` is recorded, with a notice. One reminder after `payroll.receipt_reminder_days` (default 3, 1–30). No third message.
- He can answer as long as the status is `HANDED_OVER` or `NOT_RECEIVED`, also after his reminder. After a signed sheet (`RECEIVED`) he can still say "not received". Only his own "received" ends it.
- "Not received" reaches everyone with R at once, stands first on the page, and offers three ways on: undo the record and pay; record that the transfer came back; record a newly signed sheet. The system chooses none of them.
- No login, or the login is closed: HR sees «لا حساب له في النظام: سجّل الكشف الموقّع» / "No login: record the signed sheet" on the row.
- Notices say the month, never the amount, IBAN, reference or reason.

## 6. With the next salary (carry over)
### 6.1 What it is, and what it is not
The unpaid salary of November is **not** added to the pay of December. It stands beside it and is handed over with it [D5]:
```
صافي راتب ديسمبر 2026                      5,000.00     ← payslip net, unchanged
راتب نوفمبر 2026، لم يُصرف في وقته          3,000.00     ← the carried amount
المبلغ الذي يُصرف                           8,000.00
```
Why not a line inside the net: November's payslip already counts that money. Inside December's net it would be counted twice in the year total of the employee, in the reports and later in the accounting entry. Beside the net, social insurance, the half-wage limit, absence, awards and all totals stay correct without any exception in the calculation, and `calculate`, "changed since calculation" and the approver's totals are not touched.

### 6.2 Three things that look alike
| | Unpaid salary (this spec) | Difference of a correction (T-0203) | Deduction moved on (exists) |
|---|---|---|---|
| What happened | the amount was right, the money was not handed over | the amount was wrong | a legal limit stopped a deduction |
| Arabic | راتب نوفمبر 2026، لم يُصرف في وقته | فرق تصحيح قسيمة نوفمبر 2026 | مبالغ مُرحَّلة إلى الشهر القادم |
| English | Salary of November 2026, not paid on time | Difference from the corrected payslip of November 2026 | Amounts carried to next month |
| Where | under the net | a line **inside** earnings or deductions, `CORRECTION_ADDED` / `CORRECTION_DEDUCTED`, with its month | own section; no money in this month |
| Changes gross, deductions, net | no | yes | no (next month's deductions) |
| Always whole | yes | no, what does not fit a limit waits | no |
| Undone by | move 9 | cancelling the correction | nobody, it is the law |

**Words [D6]:** never use «مُرحَّل» or «ترحيل» for an unpaid salary: the screens already use it for deductions. Say «مع الراتب القادم». In code: `carried_salary`, never `carried_forward`.

Both can meet in one person. He was never paid for November (3,000.00), and HR corrects that payslip by +200.00: November stays 3,000.00, still due as a whole; the 200.00 is a line in December's net. Neither absorbs the other. If the correction is **against** him while November is unpaid, the payments page shows `corr.against` on his row, so HR decides before paying. Nothing is netted by itself.

The listed entry «فرق راتب لم يُصرف في شهر سابق» (`PRIOR_UNDERPAYMENT`) could pay the same money a second time. From slice 1 on, the entry form shows `entry.hasDue` when that employee has an unpaid amount. It warns and does not block.

### 6.3 Which run does it go with?
The earliest **later** month of the same legal entity whose run is DRAFT or CALCULATED. No later run yet: it waits, and the next one created takes it. The later run was already sent, approved or locked and none is open: `NO_OPEN_RUN`.

| Moment | What happens |
|--------|--------------|
| Run open | shown on the run page, above the totals: `next.info`. No recalculation is asked for |
| Sent for approval | fixed from here: nobody can add or undo. The approver sees a separate line with people and sum, under the totals, not in them |
| He has no payslip in that run (left, moved to another entity) | on sending, the amount goes back to `DUE` in its own month, HR gets a notice and the send answer names him |
| Returned or rejected | still attached; undo works again |
| Locked | payable with that run. Its payments page shows him once, with both parts |
| Paid there | November shows «صُرف مع راتب ديسمبر 2026 بتاريخ …» |
| His December net is zero or below | the November amount is paid in full on its own. The minus is never taken from it |

Paying later means paying late. The dialog says so and offers «اصرف الآن» first (L2).

## 7. What each number is the sum of
All in integer halalas, from the server, always for the whole run. A filter changes only the last row of the table, which is named "of those shown" as in T-0201.

| Number | Sum of |
|--------|--------|
| **To pay** | `net_amount` of the payslips of this run with net > 0 |
| **Still due** | those with `DUE`, `ON_LIST`, `PREPARED` |
| **Paid** | those with `HANDED_OVER`, `RECEIVED` |
| **Says not received** | those with `NOT_RECEIVED` |
| **On hold** | those with `HELD` |
| **With a later salary** | those whose home is a later run, paid there or not |
| **From earlier months** | amounts whose home is this run and whose payslip is older. Always its own block with its own "paid / still due", never inside the six numbers above |

Always true, at any moment, and a property test over random orders of moves:
`to pay = still due + paid + says not received + on hold + with a later salary`.
Run net total = to pay − (sum below zero). The line `sum.below` appears only when somebody is below zero, so the page explains why its total differs from the run.

Example used below: 5,265.00 + 4,061.25 + 3,000.00 + 7,200.00 = to pay **19,526.25**; one person at 0.00; one at −150.00; net total of the run **19,376.25**.

**Zero or below:** `NOTHING_TO_PAY`, no box, not in the count of people to pay. Below zero, the row says `row.below`: the system does not take the amount next month by itself, because a deduction needs a legal ground or his consent (R-DD-01, L5). HR enters it as a deduction if it is owed.

## 8. What is frozen, and special cases
| Case | Rule |
|------|------|
| After the lock | run, payslips, entries and totals: frozen by 0020. Only the place of each amount moves |
| A recorded payment | date, method, reference and amount never change; undo and record again |
| A payslip that was printed | the block under the net of a later payslip is read from what was attached when that run was **locked**; a later move does not change the paper |
| Name or department changes later | lists and records show today's name, as the handover sheet does |
| Employee leaves with an amount due | it stays due and is paid alone at any time; the row says «انتهت خدمته في {date}». No carry over past his last day (`LEAVES_BEFORE`). The exit case (T-0152) will show the same amount and pay it through the same move 1, never as a copy |
| Employee moves to another legal entity | the old entity's run still owes it; pay it alone there |
| Hold, and he leaves | the hold stays and its review notice stays. Releasing is always a person's decision |
| Second run in the same month (T-0203 slice 2) | its payslips are their own amounts. Every key is run + employee, so nothing changes here. His payslip list shows two lines |
| Correction "paid now" (T-0203) | later: a second kind of amount with the same places and moves. Build the tables so that a nullable `correction_id` can be added; do not build it now |
| Employee missing from a locked run | he has no payslip, so no amount and no status. Slice 6 names him; his pay is entered as work days of that month in the next run (T-0203 slice 1) |
| Bank file | from slice 1 only for a LOCKED run [D7], and it leaves out everyone whose money must not be sent again, with the reason: `ALREADY_PAID`, `ON_HOLD`, `WITH_LATER_SALARY`. It can be made for chosen people. A run that is not tracked behaves as today. **Without this, the second payday would pay the first one again** |
| Bank file and an amount from an earlier month | a separate file for that month, because a wage file belongs to one month. How the platform wants late wages: UNVERIFIED (L3) |

## 9. Screens
### 9.1 Where HR finds it
- **Run page**, after the lock: the step bar gets «الصرف» / "Payment" as its last step with the state of §3.2. Main button **[صرف الرواتب / Pay salaries]** in front of the sheet and the bank file. Under it one sentence: `run.payInfo`.
- **After pressing lock**, the success message ends with this button: the first-time user is led on.
- **List of runs**: a column «الصرف» / "Payment": «باقٍ 2 · 7,061.25» or «اكتمل». An old month that is not finished is visible there.
- **Employee panel and payslip page**: block «الصرف» with status, history and the actions allowed now.
- **Employee's file**, «الرواتب السابقة»: the status beside each month; note `hist.note` changes (§9.9).

### 9.2 Payments page — `/payroll/runs/{run_id}/payments` (slice 1)
```
┌ صرف الرواتب · نوفمبر 2026 ─────────────────────────────────────────────────────────┐
│ {الكيان النظامي}  (صُرف لبعضهم)                                     العودة إلى المسير  │
│ سجّل هنا من دفعت لهم. النظام لا يحوّل أي مبلغ.                                          │
│ ┌ لم يُصرف ─────────┐ ┌ صُرف ─────────────┐                                         │
│ │ 7,061.25 ر.س     │ │ 12,465.00 ر.س     │   المطلوب صرفه 19,526.25 ر.س · 4 موظفين   │
│ │ موظفان           │ │ موظفان            │   صافي موظف واحد أقل من صفر (150.00)، لا يُصرف │
│ └──────────────────┘ └───────────────────┘                                         │
│ [ لم يُصرف 2 | صُرف 2 | لا مبلغ 2 | الكل 6 ]     ابحث ⟨          ⟩   [تصفية]            │
│ ☐  الرقم   الموظف           القسم      الصافي      الحالة                              │
│ ☐  E-002  موظف تجريبي 2    المستودع   4,061.25   لم يُصرف · منذ 3 أيام    [سجّل الصرف]  │
│ ☐  E-004  موظف تجريبي 4    المستودع   3,000.00   لم يُصرف · منذ 3 أيام    [سجّل الصرف]  │
│    مجموع المعروضين (2)                7,061.25                                      │
├─────────────────────────────────────────────────────────────────────────────────┤
│ موظفان محددان · 7,061.25 ر.س      [ سجّل الصرف ]   [ كشف التسليم ]   [ ملف البنك ]   ألغِ التحديد │
└─────────────────────────────────────────────────────────────────────────────────┘
```
| Element | Rule |
|---------|------|
| Opens on | «لم يُصرف». The tab stays in the URL; the selection does not |
| Tiles | are buttons: they choose the tab. Only tiles with people are shown besides the first two. "Says not received" comes **first** and has warning tone when > 0 |
| Filters | those of T-0201: department, job title, nationality, way of payment. Selecting "all shown" selects the filtered people |
| Own row | no box; instead `row.own`. "Select all" leaves it out |
| Days waiting | since the lock, or since the return or the undo: «منذ 3 أيام». A fact, not a legal statement |
| Selection bar | existing component; count **and sum** of the selected |
| كشف التسليم | opens the existing sheet page with these people chosen |
| ملف البنك | `payroll.run.export`; says before the download how many of the selected have no IBAN |
| Nobody due | tile turns to success tone, the tab shows `due.empty` |

**Phone (390 px):** title, one sentence, two tiles side by side, tabs in a scrolling row, then one card per person: box and name on the first line, net large at the end, status below, whole card opens the person. The bar sits at the bottom: «2 · 7,061.25» and **[سجّل الصرف]** at full width, the rest under ⋯. Touch targets ≥ 44 px.
```
┌ ☐ موظف تجريبي 2            4,061.25 ┐
│   E-002 · المستودع                  │
│   لم يُصرف · منذ 3 أيام             ›│
└─────────────────────────────────────┘
```

### 9.3 Dialog «تسجيل الصرف» (slice 1)
```
┌ تسجيل صرف راتب نوفمبر 2026 ───────────────── [×] ┐
│ موظفان · 7,061.25 ر.س                عرض الأسماء ▾ │
│ ⓘ هذا تسجيل فقط، لا يحوّل النظام أي مبلغ.            │
│   ادفع أولًا، ثم سجّل هنا.                           │
│ تاريخ الصرف *       ⟨ 2026-12-01 ⟩                  │
│ طريقة الدفع *       (•) تحويل بنكي ( ) نقدًا ( ) شيك  │
│ رقم الحوالة *       ⟨            ⟩                  │
│ ملاحظة              ⟨            ⟩ لا يراها الموظف   │
│ سيظهر للموظفَين أن راتب نوفمبر صُرف بتاريخ 2026-12-01. │
│                       [ إلغاء ] [ سجّل صرف 7,061.25 ] │
└──────────────────────────────────────────────────┘
```
- The button repeats the sum: the last look before saving. Choosing cash or cheque shows the reason field.
- For one person the title has his name. With amounts from two months the names list shows both parts.
- After saving: the dialog closes, `pay.done` is announced, the rows leave the tab, focus goes to the tab. **No undo button that disappears**: undo is on the person, always.
- Refused: the dialog stays with its values and shows §4.1. Phone: full-height sheet, action row fixed.

### 9.4 One person (panel, payslip page; slice 1, grows with each slice)
```
│ الصرف                                                        │
│ صُرف في 2026-12-01 · تحويل بنكي · ‎TRX-001‎                     │
│ سجّله {name} في 2026-12-01 10:15                              │
│ [ تراجع عن تسجيل الصرف ]                                      │
│ السجل ▾                                                      │
│   2026-12-01 10:15  سُجّل الصرف مباشرة، {name}                  │
│   2026-11-30 16:02  أُقفل المسير، المبلغ 5,265.00               │
```
Undo dialog: `undo.title`, `undo.text`, reason *, **[تراجع عن التسجيل]**. In the «صُرف» tab several people can be undone together: the remedy for "I pressed it for the wrong forty".

### 9.5 The employee — `/me/payslips` (status in slice 1, answer in slice 2)
```
┌ راتب نوفمبر 2026                       5,265.00 ر.س ┐
│ سُجّل صرف راتبك في 2026-12-01، تحويل بنكي.            │
│ هل وصلك المبلغ؟                                      │
│ [   نعم، استلمت   ]   [   لم أستلم   ]                │
│ تنزيل PDF                                            │
└────────────────────────────────────────────────────┘
```
- Today this is a table that scrolls sideways on a phone. From slice 1 each month is a card on a phone.
- "Yes" asks once: `me.confirm`. "No" opens a sheet with an optional note and `me.noText`. Both need a connection; nothing is stored on the phone.
- The open question also stands on «مساحتي» under "needs your action" (spec 12).
- What he sees: `DUE`, `ON_LIST`, `PREPARED`, `HELD` → `me.due` (a hold and its reason are told by HR, not by a label); `CARRIED` → `me.carried`; returned → `me.returned`.

### 9.6 With the next salary (slice 3)
Action on a selected person and in the bar's ⋯: «اجعله مع الراتب القادم» / "Pay with the next salary".
```
┌ راتب موظف تجريبي 4 مع الراتب القادم؟ ─────────────────┐
│ ⚠ هذا يعني أن راتب نوفمبر يصل متأخرًا. الأفضل أن تصرفه الآن. │
│ سيُصرف 3,000.00 ر.س مع راتب ديسمبر 2026، في سطر مستقل.     │
│ لا يدخل في صافي ديسمبر، ولا تُحسب عليه تأمينات أو حسميات.    │
│ السبب *  ⟨                                        ⟩     │
│ [ إلغاء ]      [ مع راتب ديسمبر ]      [ اصرفه الآن ]        │
└───────────────────────────────────────────────────────┘
```
«اصرفه الآن» is the primary button and opens §9.3. The December payments page has the block «من أشهر سابقة» above the table; his row shows the total and, under it, the two parts. A bar action takes both parts unless one part is opened and treated alone.
Payslip page, PDF, the employee's card and the handover sheet of December show the three lines of §6.1.

### 9.7 Payment lists (slice 4)
Tab «قوائم الصرف» / "Payment lists" on the payments page.
```
│ [ + قائمة جديدة ]   [ نفس قوائم الشهر الماضي ]                         │
│ عمال المستودع   الخميس 2026-12-03   12 موظفًا   41,300.00   جاهزة للتسليم  › │
│ الإدارة         الثلاثاء 2026-12-08   5 موظفين   30,900.00   مفتوحة         › │
│ ⚠ موظفان ليسا في أي قائمة · 7,061.25                     [ اعرضهم ]      │
```
- New list: name *, date *, people: by department (with those under it), job title, or chosen by name. Only people who are `DUE` are offered; the others are listed under "left out" with the reason.
- «نفس قوائم الشهر الماضي» [D8] copies names and people of last month's lists with the day moved by one month; whoever is missing now is named, and new people appear under "not in any list". This is the answer to "payday differs per employee" until named groups exist (T-0172).
- A date on a Friday, Saturday or official holiday: hint `list.restDay` with the working day before it, accepted with one press (R-WPS-03).
- List page: table, sum, **[القائمة جاهزة]** → then **[سجّل الصرف]**, **[كشف التسليم]**, **[ملف البنك]**. People paid in another way are recorded separately: the table is grouped by method (from slice 6).
- A list past its date with people unpaid: warning tone and a notice to R on the next working day.
- The warning line "not in any list" never disappears while it is true.

### 9.8 Hold, returned transfer, method and checks (slices 5, 6)
- ~~**Hold:**~~ struck (see the top): reason *, review date * (tomorrow to 60 days, default 14 days). Text `hold.text` says that a wage held back without a legal ground can be claimed. The account owner gets a notice without amount or reason [O1]. On the review date and every 7 days after: a notice to R. Never released by itself.
- **Returned transfer:** date, reason, then two buttons side by side: «صحّح الحساب البنكي» (employee's file) and «اصرفه من جديد». The row keeps «رجعت الحوالة في …» until he is paid.
- **Method per employee**, in «الراتب ومكوناته»: bank, cash or cheque, from a date; cash and cheque need a reason. Default bank. The dialog of §9.3 preselects it; a different method asks for the reason.
- **Before approval**, on the run page: "Before you send": the result of the existing month check, plus active people of the entity who are **not in the run**, by name and reason: inactive without an end date; hired after the calculation; moved to another entity. People without a contract are in the run with zero, so they come from the check. It warns and does not block: one missing IBAN must not stop everybody's salary.
- **IBAN changed after approval:** `BANK_CHANGED` for a bank transfer until a second person with R, not the one who changed it, presses «راجعت الحساب». The number is shown masked, last four digits.

### 9.9 Every screen also has
Loading skeleton · error with retry per section · no permission (existing state) · read-only: everything visible, no boxes, no buttons · not tracked: one sentence · 500+ people: the table loads as the run table does, and one save takes 500 (`pay.max`). Status is always word plus icon, never colour alone. Dates and references are left-to-right inside Arabic. New statuses are announced politely; a refusal is an alert. Focus returns to the row or to the tab.

## 10. For claude-db
One migration for slices 1–5, so that the whole state machine is checked once, and a second one for slice 6 [D9]. Names are a proposal; the guarantees are not.

| Table | Content |
|-------|---------|
| `payroll_runs` | + `payments_tracked boolean NOT NULL DEFAULT false`; the lock sets it true. Existing rows are not updated |
| `payroll_payment_lists` | run, name 1–80, pay_on, created / prepared by and at, version. An empty open list may be removed |
| `payroll_salary_places` | `run_id`, `employee_id` (FK to the payslip), `amount`, `home_run_id`, `state` (LISTED, HANDED_OVER, RECEIVED, NOT_RECEIVED, HELD, CARRIED), `list_id`; paid_on, method, reference, method_reason, note, recorded by / at; receipt_via, received_on, receipt by / at, employee_note; hold_reason, review_on; carry_reason; returned_on; idempotency_key; version; `closed_at`, `closed_as` (TAKEN_OFF, UNDONE, RETURNED, RELEASED, CARRY_UNDONE, NOT_IN_RUN, MOVED), close_reason, closed by |
| `payroll_payment_events` | insert-only: place, what, from state, to state, by, at, reason. The history on the screen reads this |
| `payroll_payment_methods` (slice 6) | employee, method, effective_from, reason; append-only; plus who checked a changed bank account, and when |

Guarantees:
1. Partial unique key on (tenant, run, employee) where `closed_at IS NULL`: one open place per amount. `DUE` has no row. `home_run_id` is null while a carried amount waits for a run that does not exist yet.
2. A trigger allows a place only for a payslip of a LOCKED, tracked run with net > 0, and only with `amount = net_amount`.
3. A trigger allows only the moves of §4. A closed row never changes; amount, run and employee never change. Payment fields are written once.
4. Place, event and audit row are in one transaction.
5. RLS forced, composite FKs, both runtime roles, no DELETE grant except for an empty open list, rows in the isolation suite. No free text, reference or IBAN in audit rows, logs or notices.
6. Indexes for the two reads of a payments page: open places by (tenant, run) and by (tenant, home_run_id).

## 11. For claude-backend: contract
All under `/v1`. Every change takes `idempotency_key` and, per amount, `expected_version` (0 = no place yet). Bulk = 1–500, all or nothing, answers with the new rows and the new summary.

| Slice | Call | Right |
|-------|------|-------|
| 1 | `GET /payroll/runs/{id}/payments` → `state`, `summary` (§7: people and sum per number), `below_zero`, `earlier` (slice 3), `items[]`: payslip_id, employee, row facts of the payslip list, amount, status, version, since, payment, `allowed_actions[]`, `is_own`, `has_login` (slice 2) | read |
| 1 | `POST /payroll/runs/{id}/payments/record` `{payslips:[{payslip_id, expected_version}], paid_on, method, reference, method_reason, note}` | R |
| 1 | `POST /payroll/runs/{id}/payments/undo` `{payslips, reason}` | R |
| 1 | `GET /payroll/payslips/{payslip_id}/payment-history` | read |
| 1 | fields `payment` on the run, on the run list, on pay history, on one payslip and on `GET /me/payslips`; bank file: LOCKED only, optional people, new skip reasons | as today |
| 2 | `POST /me/payslips/{run_id}/receipt` `{answer: RECEIVED \| NOT_RECEIVED, note, expected_version}` | own only, no ids of others |
| 2 | `POST /payroll/runs/{id}/payments/received` `{payslips, received_on}` · `…/received/undo` `{payslips, reason}` | R |
| 3 | `POST /payroll/runs/{id}/payments/carry` `{payslips, reason}` · `…/carry/undo`; the run answers `carried_salaries {people, amount, target_month}` | R |
| 4 | `GET, POST /payroll/runs/{id}/payment-lists` · `GET, PATCH, DELETE /payroll/payment-lists/{id}` · `POST …/people` (add, take off) · `…/prepare` · `…/reopen` · `POST /payroll/runs/{id}/payment-lists/copy-last-month` | R, read |
| 5 | `POST /payroll/runs/{id}/payments/hold` · `…/release` · `…/returned` | R |
| 6 | `GET, POST /payroll/employees/{id}/payment-method` · `GET /payroll/runs/{id}/missing-people` · `POST /payroll/employees/{id}/bank-account-check` | R |

`{id}` of the run is always the run where HR stands (the home run). An amount from an earlier month is named by its own payslip id.
`allowed_actions` comes from the same table of moves the server checks, so a button never promises what is refused.
Events: `payroll.run.locked` opens the task "pay salaries" (slice 2); it closes when the month is `DONE`. If someone becomes open again, a new task names only him.
Notices: `SALARY_PAID` (employee), `SALARY_RECEIPT_REMINDER` (employee), `SALARY_NOT_RECEIVED` (R), `SALARY_SHEET_RECORDED` (employee: HR recorded his signed sheet), `SALARY_RECORD_UNDONE` (employee, only if he was told), slice 3 `SALARY_CARRY_FAILED` (R), slice 4 `PAYMENT_LIST_LATE` (R), slice 5 `SALARY_HELD` (account owner), `SALARY_HOLD_REVIEW` (R). In slice 1 nobody is notified: the employee sees the status on his payslip.

## 12. Slices
| # | HR can now | Who, in order | Size |
|---|-----------|---------------|------|
| **1** | **record who was paid, see who is still due in every month, pay one person alone, undo; the employee reads "paid on …"; the bank file no longer contains who was paid** | db → backend → web | largest base, smallest screen set |
| 2 | get proof: the employee confirms or says "not received"; HR records the signed sheet; reminder; task closes when all is paid | backend → web | small |
| 3 | pay a forgotten salary with the next one, as its own line | backend → web | medium |
| 4 | plan several paydays with lists, copy last month's lists, close a list as ready | backend → web | medium |
| 5 | ~~hold a salary,~~ record a returned transfer | backend → web | small |
| 6 | payment method per person; before approval see who is missing or has no IBAN; second look at a changed IBAN | db → backend → web | medium |

**First: slice 1.** It answers the Owner's main question, "who has not received, and how much?", and already covers two of his sentences: several paydays (record each group on its day) and the forgotten employee who is paid alone. Slices 2 and 3 complete his words; 4 to 6 save work and prevent mistakes. Each can go live alone. 5 needs only 1 and may be moved before 4.
T-0203 slice 1 is independent: it touches the calculation, this spec does not. The two meet only in the payslip page, its PDF and the run page: merge one before the other starts on those files.

### Tried by a first-time user (invented data, nobody explains)
1. Lock the month. Without help, find where to record the payment.
2. Record two of four people by transfer. Say aloud who is still due and how much: 2 people, 7,061.25.
3. Pay one of them alone in cash: the system asks why not through the bank.
4. Undo one that was wrong; find both steps in the history.
5. Download the bank file: the paid people are not in it, with the reason.
6. In a second browser record the same person again: refused with name and time.
7. Sign in as the employee on a phone: find that the salary was paid, and when. (Slice 2: say "not received"; HR sees it first on the page.)
8. (Slice 3) Put a forgotten salary with December: December's net, social insurance and year total do not change; the line stands under the net.

### Acceptance beyond the card
- [ ] §7 equation after every step of random sequences, for runs with zero, negative and carried amounts.
- [ ] Every pair (status, move) not in §4 is refused (table-driven test), with its sentence in both languages.
- [ ] Two transactions on one amount: one record, one 409, never 500.
- [ ] Year total, payroll report and run totals are the same before and after recording and carrying.
- [ ] A run locked before the release shows no one as unpaid.
- [ ] Correction line and carried salary on one payslip: two names, two places, right sum.

## 13. Copy (ar / en)
Statuses: §3. Refusals: §4.1. Counts use the plural forms of README; the main form is given. No verb is gendered by a name.

| Key | Arabic | English |
|-----|--------|---------|
| `pay.title` | صرف الرواتب · {month} | Pay salaries · {month} |
| `pay.lead` | سجّل هنا من دفعت لهم. النظام لا يحوّل أي مبلغ. | Record here who you paid. The system does not transfer any money. |
| `run.payInfo` | المسير مقفل. بقي أن تدفع الرواتب وتسجّل من دُفع له. | The run is locked. What remains is to pay, and to record who was paid. |
| `sum.due` · `sum.paid` | لم يُصرف · صُرف | Not paid yet · Paid |
| `sum.denied` · `sum.held` · `sum.later` | يقولون: لم نستلم · موقوف · مع راتب لاحق | Say not received · On hold · With a later salary |
| `sum.total` | المطلوب صرفه | To pay |
| `sum.below` | صافي {n} من الموظفين أقل من صفر ({amount})، ولا يُصرف لهم شيء. لذلك يختلف المطلوب صرفه عن صافي المسير. | {n} employees have a net below zero ({amount}) and are paid nothing. That is why this total differs from the net of the run. |
| `due.empty` | لا أحد بقي دون صرف في هذا الشهر. | Nobody is left unpaid this month. |
| `row.since` | منذ {n} أيام | for {n} days |
| `row.own` | راتبك أنت: يسجّله شخص آخر. | Your own salary: somebody else records it. |
| `row.below` | الصافي أقل من صفر. لا يخصم النظام هذا المبلغ لاحقًا من نفسه. | Net below zero. The system does not deduct this later by itself. |
| `pay.one` · `pay.many` | سجّل الصرف · سجّل صرف {amount} | Record payment · Record {amount} as paid |
| `pay.dialog` | تسجيل صرف راتب {month} | Record the payment of {month} |
| `pay.recordOnly` | هذا تسجيل فقط، لا يحوّل النظام أي مبلغ. ادفع أولًا، ثم سجّل هنا. | This is only a record; the system transfers nothing. Pay first, then record it here. |
| `pay.date` · `pay.method` · `pay.ref` · `pay.refCheque` | تاريخ الصرف · طريقة الدفع · رقم الحوالة · رقم الشيك | Payment date · Payment method · Transfer number · Cheque number |
| `pay.refHint` | يكفي رقم واحد لكل المحددين، مثل رقم الدفعة في البنك. | One number for everyone selected is enough, such as the bank's batch number. |
| `pay.why` | لماذا لم يُصرف عن طريق البنك؟ | Why was it not paid through a bank? |
| `pay.whyHint` | الأصل في النظام أن تُدفع الأجور عن طريق البنك. السبب للموارد البشرية فقط. | By law wages are paid through a bank as a rule. Only HR sees the reason. |
| `pay.beforeLock` | هذا التاريخ قبل قفل المسير. تأكد منه. | This date is before the run was locked. Please check it. |
| `pay.employeeSees` | سيظهر لكل موظف أن راتب {month} صُرف بتاريخ {date}. | Each employee will see that the salary of {month} was paid on {date}. |
| `pay.done` | سُجّل الصرف لـ {n} من الموظفين. بقي {m} لم يُصرف لهم. | Payment recorded for {n} employees. {m} are still unpaid. |
| `pay.rest` | سجّل الباقين ({n}) | Record the other {n} |
| `pay.max` | يمكن تسجيل 500 موظف في المرة الواحدة. | You can record 500 employees at a time. |
| `undo.open` · `undo.title` | تراجع عن تسجيل الصرف · التراجع عن تسجيل الصرف؟ | Undo this record · Undo the payment record? |
| `undo.text` | يعود المبلغ إلى ما كان عليه قبل التسجيل، ويبقى في السجل ما حدث وسببه. هذا لا يعيد مالًا دُفع فعلًا. | The amount goes back to where it was before. The history keeps what happened and why. This does not bring back money that was really paid. |
| `undo.reason` | سبب التراجع | Reason |
| `reason.len` | اكتب السبب في 10 أحرف على الأقل. | Write a reason of at least 10 characters. |
| `ev.direct` · `ev.list` | سُجّل الصرف مباشرة · سُجّل الصرف من قائمة {date} | Payment recorded directly · Payment recorded from the list of {date} |
| `me.due` | لم يُسجَّل صرف هذا الراتب بعد. للاستفسار راجع الموارد البشرية. | This salary is not recorded as paid yet. Ask HR if you have a question. |
| `me.paid` | سُجّل صرف راتبك في {date}، {method}. | Your salary was recorded as paid on {date}, {method}. |
| `me.ask` · `me.yes` · `me.no` | هل وصلك المبلغ؟ · نعم، استلمت · لم أستلم | Did you get the money? · Yes, I received it · I did not receive it |
| `me.confirm` | تأكيد استلام راتب {month}؟ لا يمكنك التراجع عن التأكيد بعد ذلك. | Confirm that you received the salary of {month}? You can't take this back. |
| `me.noText` | ستصل إجابتك إلى الموارد البشرية الآن. قد يحتاج التحويل البنكي وقتًا، ويمكنك تأكيد الاستلام لاحقًا إن وصل. | HR gets your answer now. A bank transfer can take some time; you can still confirm later if it arrives. |
| `me.noted` | وصلت إجابتك إلى الموارد البشرية. | HR has your answer. |
| `me.gone` | تغيّر سجل هذا الراتب قبل إجابتك، ولم يُحفظ شيء. هذه حالته الآن. | The record of this salary changed before your answer. Nothing was saved. This is its status now. |
| `me.carried` | لم يُصرف هذا الراتب في وقته، وسيُصرف مع راتب {month}. | This salary was not paid on time and will be paid with the salary of {month}. |
| `me.returned` | رجعت الحوالة من البنك. تأكد من حسابك البنكي مع الموارد البشرية. | The bank sent the transfer back. Please check your bank account with HR. |
| `rec.sheet` · `rec.sheetDate` | سجّل الكشف الموقّع · تاريخ التوقيع على الكشف | Record the signed sheet · Date signed |
| `rec.byHim` · `rec.byHr` | أكّده الموظف في {at} · سجّله {name} من كشف موقّع بتاريخ {date} | Confirmed by the employee on {at} · Recorded by {name} from a sheet signed on {date} |
| `rec.waiting` | بانتظار تأكيد {n} من الموظفين | Waiting for {n} employees to confirm |
| `next.open` · `next.title` | اجعله مع الراتب القادم · راتب {name} مع الراتب القادم؟ | Pay with the next salary · Pay the salary of {name} with the next one? |
| `next.warn` | هذا يعني أن راتب {month} يصل متأخرًا. الأفضل أن تصرفه الآن. | This means the salary of {month} arrives late. It is better to pay it now. |
| `next.text` | سيُصرف {amount} مع راتب {next}، في سطر مستقل. لا يدخل في صافي {next}، ولا تُحسب عليه تأمينات أو حسميات. | {amount} will be paid with the salary of {next}, on its own line. It is not part of the net of {next}, and no social insurance or deduction is calculated on it. |
| `next.now` · `next.later` | اصرفه الآن · مع راتب {next} | Pay it now · With the salary of {next} |
| `next.info` | مع هذا الراتب يُصرف أيضًا {amount} لـ {n} من الموظفين عن أشهر سابقة. ليس ضمن مجاميع المسير. | {amount} from earlier months is also paid with this salary, for {n} employees. It is not in the totals of the run. |
| `slip.old` · `slip.total` | راتب {month}، لم يُصرف في وقته · المبلغ الذي يُصرف | Salary of {month}, not paid on time · Amount paid out |
| `corr.against` | لهذه القسيمة تصحيح بمبلغ {amount} على الموظف، ويُحسم في مسير لاحق. المبلغ هنا لم يتغير. | This payslip has a correction of {amount} against the employee, deducted in a later run. The amount here has not changed. |
| `entry.hasDue` | لهذا الموظف راتب {month} لم يُصرف ({amount}). إن كنت تقصده فلا تضفه هنا حتى لا يُدفع مرتين، واصرفه من «صرف الرواتب». | The salary of {month} ({amount}) is still unpaid for this employee. If you mean that one, don't add it here or it is paid twice. Use "Pay salaries". |
| `list.new` · `list.copy` | قائمة جديدة · نفس قوائم الشهر الماضي | New list · Same lists as last month |
| `list.none` | {n} من الموظفين ليسوا في أي قائمة · {amount} | {n} employees are not on any list · {amount} |
| `list.ready` · `list.readyText` | القائمة جاهزة · بعدها لا يُضاف إليها أحد. تسجّل الصرف عند الدفع. | List is ready · After this nobody can be added. Record the payment when you pay. |
| `list.restDay` | {date} يوم راحة أو عطلة. يوم العمل الذي قبله {before}. | {date} is a rest day or holiday. The working day before it is {before}. |
| `list.late` | مضى موعد قائمة {name}، وبقي {n} لم يُصرف لهم. | The date of the list {name} has passed and {n} people are unpaid. |
| `hold.open` · `hold.title` | أوقف الراتب · إيقاف صرف راتب {name}؟ | Hold salary · Hold the salary of {name}? |
| `hold.text` | يبقى المبلغ حقًا للموظف ويظهر هنا حتى ترفع الإيقاف. تأخير الأجر دون سبب نظامي قد يعرّض المنشأة لمطالبة. | The amount still belongs to the employee and stays here until you release it. Holding a wage without a legal reason can lead to a claim. |
| `hold.review` · `hold.release` | تاريخ المراجعة · ارفع الإيقاف | Review date · Release |
| `back.open` · `back.row` | رجعت الحوالة · رجعت الحوالة في {date} | Transfer came back · Transfer came back on {date} |
| `back.fix` · `back.again` | صحّح الحساب البنكي · اصرفه من جديد | Correct the bank account · Pay again |
| `wps.reason.ALREADY_PAID` · `ON_HOLD` · `WITH_LATER_SALARY` | سُجّل صرف راتبه · راتبه موقوف · يُصرف مع راتب لاحق | Already recorded as paid · Salary on hold · Paid with a later salary |
| `wps.notLocked` | يُحمَّل ملف البنك بعد قفل المسير، لأن المبالغ قد تتغير قبله. | The bank file is available after the lock, because amounts may change before it. |
| `hist.note` (changed) | تعرض القائمة الأشهر المقفلة. «صُرف» تعني أن الموارد البشرية سجّلت الدفع، و«تأكد الاستلام» تعني أن الموظف أكّده أو وقّع عليه. | The list shows locked months. "Paid" means HR recorded the payment; "receipt confirmed" means the employee confirmed or signed. |
| `notice.paid` | سُجّل صرف راتب {month}. افتح القسيمة وأكّد الاستلام. | The salary of {month} was recorded as paid. Open the payslip and confirm. |
| `notice.denied` | {name} يقول إن راتب {month} لم يصل. | {name} says the salary of {month} did not arrive. |
| `notice.sheet` | سجّلت الموارد البشرية أنك وقّعت على استلام راتب {month}. إن لم يصلك المبلغ فافتح القسيمة واختر «لم أستلم». | HR recorded that you signed for the salary of {month}. If the money did not arrive, open the payslip and choose "I did not receive it". |
| `notice.undone` | أُلغي تسجيل صرف راتب {month}. للاستفسار راجع الموارد البشرية. | The payment record for {month} was withdrawn. Ask HR if you have a question. |

## 14. Decisions taken
| # | Decision | Why |
|---|----------|-----|
| D1 | Lists and holds start after the lock. The card had lists before it | before the lock people and amounts change with each calculation; a list then promises what is not decided. Copying last month's lists makes the late start cheap |
| D2 | A month is complete without the employees' answers | otherwise one person without a phone keeps it open for ever |
| D3 | Months locked before this function are not tracked | no invented history and no false alarm |
| D4 | No editing of a recorded payment, undo and record again | one mechanism; the history stays readable |
| D5 | An unpaid salary stands under the net of the next payslip, not inside it. The card says "its own line": it is one | §6.1: no double counting, no change to the calculation |
| D6 | «مع الراتب القادم», never «مُرحَّل» | the word already means deductions |
| D7 | Bank file only after the lock, and without people already paid | the greatest risk of a double payment today |
| D8 | "Same lists as last month" instead of named groups | groups are T-0172 |
| D9 | Schema for slices 1–5 at once | claude-db may split it if review gets too large |
| D10 | A negative net is never taken from an unpaid or a later salary by the system | R-DD-01 |
| D11 | Build order 1, 2, 3, then lists | recording per group already gives several paydays |

## 15. Open legal points, with the safe default
Nobody builds a legal statement from this table; the sources are in `knowledge/saudi-labor-rules.md`.

| # | Question | Rule seen | Default until answered |
|---|----------|-----------|------------------------|
| L1 | When may a wage be paid in cash or by cheque at all? | R-WPS-02 | bank is preselected; cash and cheque need a written reason |
| L2 | From which day is a wage late, and may an agreed delay exist? | R-WPS-01, R-WPS-08, R-DD-04 | the screen calls it late, offers "pay now" first, asks for a reason, names no penalty |
| L3 | How does the official wage file treat several paydays, late wages and a returned transfer in one month? | R-WPS-04, R-WPS-07, UNVERIFIED | one file per wage month; only people not yet paid; no promise that it is accepted |
| L4 | When may a whole wage be held? | R-DD-01, R-DD-04 | allowed with reason and review date, warning text, reminder, never automatic |
| L5 | A negative net: may the debt be deducted later? | R-DD-01, R-DD-02 | never by itself; HR enters it and answers for the ground |
| L6 | Is a press on the phone enough proof of receipt? | not researched | the signed sheet stays available beside it |
| L7 | Deadline for the last salary of a leaver | R-EOS-12 | the amount stays first in "still due" with his last day; no deadline is shown |
| L8 | Payment to another person (authorised, heirs) | not researched | not offered; hold it, or record it with a note after advice |

## 16. Questions only the Owner can answer (neither stops slice 1)
| # | Question | Recommendation |
|---|----------|----------------|
| O1 | هل إيقاف راتب موظف يحتاج موافقتك، أم يكفي أن يصلك إشعار؟ (before slice 5) | **Notice only.** It is rare and has a reason and a review date. An approval would let the salary wait longer |
| O2 | هل يستلم أحد راتبه نقدًا اليوم؟ وكم عددهم تقريبًا؟ (before slice 6) | **Keep cash with a written reason** until L1 is answered. If nobody is paid in cash, switch cash and cheque off |

## 17. Not here
Sending money or talking to a bank · the layout of the company's own bank (T-0204) · holding or paying part of a salary · a separate calculation per payday · who may do which step (T-0181) · exit case (T-0152) · paying a correction at once, a second run, closing the month (T-0203) · receipt photos (later; the file store exists).
