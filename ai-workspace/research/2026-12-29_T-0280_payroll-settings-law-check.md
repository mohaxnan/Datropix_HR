# T-0280 S0 — Law check: which bases and formulas a company may choose in payroll settings

> **Research reference, not legal advice. Points marked LAWYER need a Saudi lawyer before an external customer uses them.**
> Author: claude-research · 2026-12-29 · Card: `tasks/backlog/T-0280_payroll-settings-screens.md` (S0, part 1). The ADR is separate.

## 0. Sources and how this was verified

| ID | Source | URL | Read |
|----|--------|-----|------|
| L | Labor Law (نظام العمل), consolidated text, Bureau of Experts | https://laws.boe.gov.sa/BoeLaws/Laws/LawDetails/08381293-6388-48e2-8ad2-a9a700f2aa94/1 | 2026-12-29, Arabic text of every article cited here |
| R | Implementing Regulation and annexes (اللائحة التنفيذية), HRSD PDF 2025-04. Annex 1 = model work regulation, Annex 5 = unified contract | https://www.hrsd.gov.sa/sites/default/files/2025-04/%D8%A7%D9%84%D9%84%D8%A7%D8%A6%D8%AD%D8%A9%20%D8%A7%D9%84%D8%AA%D9%86%D9%81%D9%8A%D8%B0%D9%8A%D8%A9%20%D9%84%D9%86%D8%B8%D8%A7%D9%85%20%D8%A7%D9%84%D8%B9%D9%85%D9%84%20%D9%88%D9%85%D9%84%D8%AD%D9%82%D8%A7%D8%AA%D9%87%D8%A7.pdf | 2026-12-29, the parts cited |
| G | HRSD awareness guide to rights and duties, 2025. A guide, not a legal text | https://www.hrsd.gov.sa/sites/default/files/2025-12/dlyl-tw-wy-balhqwq-walwajbat-lashab-al-ml-wal-mal.pdf | 2026-12-29 |
| M | Ministry of Justice labor calculator (الحاسبة العمالية). It calls itself a trial version for guidance (إصدار استرشادي تجريبي) | https://portaleservices.moj.gov.sa/LaborCalculator/LaborCalculator.aspx | 2026-12-29, run with invented wages |
| M2 | Manual of that calculator | https://www.moj.gov.sa/Documents/LaborCalculatorServiceManual.pdf | 2026-12-29 |
| K | Our earlier readings: `knowledge/saudi-labor-rules.md`, `knowledge/overtime-hourly-wage.md`, `research/2026-12-12_T-0127_…` | in this repository | reused, not researched again |

**Not read:** the HRSD labor education site (connection refused), the HRSD end-of-service calculator (404), any court judgment, any Qiwa page.

**Certainty:** CLEAR = in the words of the law · READING = the law leaves room, this is our interpretation · NOT FOUND = no text found.

**Did the 2025 amendments change this?** Royal Decree M/44 (in force 20/8/1446H) touched two articles used here. Art. 107(1) keeps the same
rate and adds compensatory leave. Art. 72 changes the objection to a penalty. Art. 2 only gained two definitions (not wage, not month).
Arts. 70, 77, 84–86, 91–93, 96, 98, 109, 111 and 117 show no M/44 change; Art. 77 has its text from M/46 (1436H). The Bureau of Experts page
shows no decree after M/44, and the HRSD page (dated 2026-12-16) still offers the 2025-04 regulation. One web search for a later change found none.

**Symbols:** T = full monthly actual wage (الأجر الفعلي); B = basic wage (الأجر الأساسي); H = real hours of the employee's working day.

## 1. Summary

| # | Setting | Limit | Article | Certainty | What the server refuses |
|---|---------|-------|---------|-----------|-------------------------|
| 1 | End-of-service base | **LOWEST: the last T**, all fixed allowances included. Only commissions, sales percentages and similar items that vary by nature may be left out, and only **by agreement** | 2, 84, 86, 8 | CLEAR (base and exception). READING that housing and transport are inside | A base without basic, housing, transport or any other fixed cash allowance. Leaving out a variable item without a recorded agreement |
| 1b | End-of-service rates | **LOWEST:** ½ month for each of the first 5 years, 1 month after, part years pro rata. Resignation: 1/3 from 2 to 5 years, 2/3 above 5, all from 10 | 84, 85 | CLEAR; day method READING | Lower rates or fractions, or later steps |
| 2 | Leave pay and payout of the balance | **LOWEST: T / 30 per day.** Art. 86 does not name leave, so commissions stay in | 2, 109, 111 | CLEAR (wage). READING (/ 30, commissions) | A base below T; a divisor above 30; a payout that needs a minimum number of days; cash for leave during service |
| 3 | Art. 77 compensation | **LOWEST:** open-ended contract: 15 days of T per year of service. Fixed term: T for the rest of the term. **Never below 2 × T**. An amount fixed in the contract replaces this | 2, 77 | CLEAR (rule, minimum). READING (T; part years) | A base below T; fewer than 15 days; a result below 2 × T, unless the contract fixes an amount |
| 4 | Overtime hour | **LOWEST: T / 30 / h + 50 % × B / 30 / h**, with h = 8, or H when H is shorter | 2, 107(1); R Annex 5 cl. 11.4 | CLEAR (rate). READING (divisor) | B instead of T in the first part; a premium below 50 % of B; h above 8; h above H |
| 4b | Hours a day (policy) | HIGHEST: 8 a day or 48 a week. Ramadan, Muslims: 6 a day or 36 a week | 98 (exceptions 99, 100, 106, 108) | CLEAR | Normal hours above the limit without a recorded exception |
| 5a | Absence or unpaid leave, per day | **HIGHEST: T / 30**, only for days not worked; for a whole month never more than T | 2, 92–94; R Annex 1 | READING | More than T / 30 a day; more days than were lost |
| 5b | Late or early leave, per hour | **HIGHEST: T / 30 / H**, only for minutes really lost; in one day never more than the wage of the day | none; M | NOT FOUND in the law; M does it this way | A divisor below 30 × H; a multiplier above 1; a fixed amount per lateness |
| 5c | Missing punch | **HIGHEST: 0** while the person worked. If absence or lateness is confirmed: 5a or 5b | none | NOT FOUND | A fixed amount, or an automatic day, for a missing punch |
| 5d | Penalties (الغرامات) | HIGHEST: 5 days' wage per violation and 5 days' wage per month; one penalty per violation | 66, 67, 70, 71 | CLEAR; base of the day READING | A penalty made by a payroll formula; anything above the limits |
| 5e | All deductions together | HIGHEST: half of the wage due (الأجر المستحق), unless the court allows more. Employer loans: 10 % of the wage | 92, 93 | CLEAR; what counts READING | As built in T-0229; no setting may raise it |
| 6 | Day basis | Paid day: divisor **at most 30**. Deducted day: divisor **at least 30**. Part month: no rule | 2 | CLEAR (month = 30 days unless the contract or work regulation says otherwise). Rest READING / NOT FOUND | See the table in § 2.6 |
| 7 | Sick leave deduction | **HIGHEST:** days 1–30: 0; days 31–90: 25 % of T / 30; days 91–120: T / 30 | 117; R Art. 24 | CLEAR (steps). READING (/ 30) | A deduction in the first 30 days; more than 25 % in the next 60; any deduction on an official holiday |

## 2. Notes

### 2.1 End of service
- Art. 84: «ويتخذ الأجر الأخير أساسًا لحساب المكافأة». Art. 2: «الأجر: الأجر الفعلي», that is basic plus the other increments due under the
  contract or work regulation. So "basic only" and "basic + housing" are below the law when the employee has other fixed allowances.
- Art. 86 is the only exception: by agreement, all or some commissions, sales percentages «وما أشبه ذلك من عناصر الأجر ... قابلة بطبيعتها
  للزيادة والنقص». A fixed monthly allowance does not vary by nature. A company setting alone is no agreement: record it per employee, with its date.
- Benefits in kind (الميزات العينية) promised in the contract or work regulation are wage too, valued at up to 2 months of B a year unless valued higher there.
- Piece work: average of the last year. Pay made only of commissions: average per day really worked (Art. 96). Basic plus commission: method NOT FOUND (LAWYER).
- Repayment of expenses, and overtime pay, in the last wage: NOT FOUND (LAWYER). Safe default for a fixed monthly amount: it counts.
- M2 agrees with T: its example result, 78,333.33, is only reached with the full wage. It counts the days after the full years on a 360-day year. Our
  365 can differ by a few riyals either way (open question Q8 in `saudi-labor-rules.md`).
- **Gap in our code today:** `EosRules::problems` (`backend/crates/eos/src/rules.rs`) accepts a base without housing or other allowances, rates of 0 and any
  resignation fractions. It only checks ranges. The legal floor is missing there.

### 2.2 Leave
- Art. 109: leave is «بأجر يدفع مقدمًا». Art. 111: on leaving, «أجرة عن أيام الإجازة المستحقة», also for part years. Both use الأجر = T.
- M pays 10 days on a wage of 9,000 as 3,000, that is T / 30.
- Art. 111 has no minimum number of days, so a "minimum leave days" setting may decide when leave can be **taken** or its pay **advanced**. It may never cut the
  payout at the end of service.
- **Leave counted in working days:** T / 30 per day may then be too low, because 21 working days off are about 29 calendar days of pay. NOT FOUND (LAWYER). Safe default:
  T / working days of the month for such contracts, or turn the days into calendar days first.

### 2.3 Art. 77
- «أجر خمسة عشر يوماً عن كل سنة», or the rest of the term, and «يجب ألا يقل ... عن أجر العامل لمدة شهرين».
- The two-month minimum names only paragraphs 1 and 2. An amount fixed in the contract may therefore be lower: CLEAR in the words, but show a warning (LAWYER).
- Part years: Art. 77 says "each year" and nothing on parts. We pay pro rata, which is better for the employee than full years only. Keep it.
- M: 9,000 wage, one year, open-ended contract → 18,000, that is 2 × T.

### 2.4 Overtime and hour rates
- Art. 107(1): «أجر الساعة مضافاً إليه (50%) من أجره الأساسي». Annex 5 cl. 11.4 says the hour is of the **total** wage (الإجمالي). G and M agree.
- The law gives no divisor. Two official tools differ when the day is not 8 hours:

| Day | G (guide) | M, tested with B 6,000 and T 9,000, 10 hours | Our limit |
|-----|-----------|-----------------------------------------------|-----------|
| 8 h | / 30 / 8 | 500.00 = / 30 / 8 | / 30 / 8 |
| 6 h | no example | 666.67 = / 30 / 6 | / 30 / 6 |
| 10 h | no example | 400.00 = / 30 / 10 | / 30 / 8 (better for the employee) |

- **Ramadan:** no text says which hour applies. M follows the hours a user types, so 6 hours give the higher rate. Safe default for people on reduced hours: / 30 / 6
  in Ramadan (LAWYER, Q4). The switch is a schedule flag set by HR, never a field for religion.
- A day longer than 8 hours priced on its real hours (h = H) is supported by M but not by G. Do not offer it before the lawyer answers (question 9 of the lawyer page). **Our setting
  already has this choice** (`OvertimeDayRule::Contract`, T-0218): claude-orch decides whether it stays open.
- **One number cannot serve both sides.** Overtime needs hours **at most** 8; lateness needs hours **at least** H. With H = 9.6, "8" for lateness takes 1.2 days' wage
  for one lost day. An hour rate policy (S5) therefore needs two values, or one value plus these two limits.
- All hours worked on holidays are overtime (Art. 107(3)). Compensatory leave instead of pay: with the employee's consent, at least 1.5 hours per hour (R Art. 22 bis).

### 2.5 Absence, lateness, missing punch
- No article gives a formula. The limit follows from Art. 2 (month = 30) and Art. 94 (a deduction for a reason not in the law, without written consent, can be ordered back, with a
  fine of up to double). More than the wage of the lost time is a **penalty**: it needs the penalty rules (Arts. 66–72), not a payroll formula.
- A lower base (B, or B + housing) or a longer divisor takes less. It is always allowed.
- M prices a day of absence as (wage **after social insurance**) / 30, and an hour as that / H: with 8,400 after insurance, 1 day + 1 hour gave 326.67 for H = 6 and 308.00 for H = 10.
  Our T / 30 before insurance is a little more. READING; safer for the employee is the M value (LAWYER). Keep T / 30 as the ceiling and the built-in value until then.
- Lateness up to 60 minutes: the model schedule (Annex 1, rows 1–5) does not mention the wage of the minutes, rows 6–9 do. Whether a company may deduct it for rows 1–5 is
  question 10 of the lawyer page. Safe default for a **new** company: off for lateness up to 60 minutes.
- Missing punch: safe default off. It opens an issue for a person to settle; only a confirmed absence or lateness costs money.
- The day of a penalty: "أجر" in Art. 70 reads as T. Our B / 30 takes less and is safe (Q11).

### 2.6 Day basis
Art. 2: «الشهر: ثلاثون يوماً ما لم ينص على خلاف ذلك في عقد العمل أو في لائحة تنظيم العمل». A choice other than 30 must therefore stand in the contract or the work regulation.

| Basis | Daily wage that is **paid** (leave, settlement) | Daily wage that is **deducted** | Part month (joiner, leaver) |
|-------|------------------------------------------------|--------------------------------|------------------------------|
| Always 30 | Allowed, the default | Allowed, the default and the ceiling | Allowed by reading; M does it: 16–31 January = 16 / 30, 16–28 February = 13 / 30 |
| Calendar days | In a 31-day month it pays less than T / 30: refuse | 31 days: less is taken, allowed. 28 or 29 days: more than T / 30, so take T / 30 | Allowed by reading (built today): 16 / 31 and 13 / 28 |
| Working days | Pays more, allowed | Takes more (T / 22): refuse | NOT FOUND: do not offer |

- **Part month, LAWYER (Q17):** neither basis is always better. / 30 pays more in a month of 31 days, calendar days pay more in February. The choice that is safe for the employee is the
  **higher of the two**, never above T. The built-in rule today is calendar days, which pays less than / 30 in 31-day months. Changing the default is a decision for claude-orch.
- With / 30, a joiner on 2 February would get 27 / 30, losing 3 days' wage for one day not worked. If / 30 is offered, apply the "higher of the two" rule.

### 2.7 Sick leave
- Art. 117: 30 days full wage, 60 days at three quarters, 30 days without wage, within the year that starts on the first sick leave (built: T-0169, T-0228).
- The **pay** is a share of T, so "75 % of basic" is below the law. Written as a **deduction**, 25 % of a lower base takes less and is allowed.
- Official holidays inside sick leave: full wage (R Art. 24). A company may pay more than the steps, never less.

## 3. Rules for the server (input for the ADR)
1. Compare **amounts per employee**, not only the formula: a formula can be legal for an employee without allowances and illegal for the next one.
2. Paid item: result ≥ the legal amount of § 1. Deducted item: result ≤ the legal amount. The answer names the article and the legal value.
3. At saving, refuse what is always wrong: a fixed allowance missing from the end-of-service, leave or Art. 77 base, a premium below 50 %, a divisor on the wrong side of 30.
4. Leaving out a commission needs the date of the employee's agreement; without it, it counts.
5. Employee consent does not lower these floors: Art. 8 voids a condition against the law, unless it is better for the worker.

## 4. Options we may offer now
- End of service, leave payout, Art. 77: T, or anything higher. Commissions out of end of service with a recorded agreement (Art. 86).
- Overtime: T / 30 / 8 (or a shorter real day) + 50 % of B, or a higher premium or a shorter hour value.
- Absence and unpaid leave: base B, B + chosen allowances, or T; divisor 30, or calendar days with T / 30 as ceiling.
- Lateness and early leave: same bases, / 30 / real hours of the day, on or off, with free minutes. "Lateness up to 60 minutes" carries the LAWYER mark.
- Missing punch: no money, only an issue to settle.
- Sick leave: the steps of Art. 117, or better.
- Part month: calendar days (built today) or the higher of calendar days and / 30. Both carry the LAWYER mark.

## 5. Options we must not offer yet
- **Against the law:** end of service, leave payout or Art. 77 on basic only, or basic + housing, for somebody with other fixed allowances; overtime on basic only; a minimum balance for the
  leave payout at the end of service; cash for leave during service; a fixed amount for lateness or a missing punch outside the penalty rules.
- **Waiting for the lawyer:** overtime on a day longer than 8 hours; / 30 alone for a part month; working days for deductions or a part month; calendar days for a paid day; leaving expense
  repayments out of the end-of-service base; T / 30 for leave that is counted in working days.

## 6. New questions for the lawyer
The other open points are already on the lawyer page or in `knowledge/saudi-labor-rules.md` § 13 (Q3, Q4, Q8, Q10, Q11, Q17, Q20).
1. Basic plus commission without an Art. 86 agreement: which period gives the average for end of service and leave payout?
2. Do fixed expense repayments and regular overtime pay count in the "last wage"?
3. Leave counted in working days: what is the wage of one unused day at the end of service?
4. Absence: is the day T / 30 before social insurance, or after it as in the calculator of the Ministry of Justice?
5. Art. 77: may an amount fixed in the contract be below two months' wage?
