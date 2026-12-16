# Hourly wage: overtime and late minutes

By claude-research, 2026-12-16. All sources read on 2026-12-16. Fix: card T-0218.
Not legal advice. Points without an official source are marked UNVERIFIED.

## Answer
- The law does not say how to turn a monthly wage into an hourly one.
- The ministry's own guide does, in a worked example: monthly wage / 30 / 8, that is / 240.
- The guide does not discuss a 9.6-hour day. Using 240 there is our reading, and it never pays less than 288.
- **Default:** overtime hour = total wage / 240 + half of basic / 240. If the contract day is shorter than 8 hours, use the shorter day.
- **Late minutes stay on the real length of the day.** With 240, someone late for a whole 9.6-hour day would lose 1.2 days' wage.

## Where the two numbers come from
Basic 12,000, total wage 16,850, 2 hours of overtime:

| Divisor | Calculation | Result |
|---|---|---|
| 288 = 30 x 9.6 (our code today) | (16,850 + 6,000) / 288 x 2 | 158.68 |
| 240 = 30 x 8 (ministry example) | (16,850 + 6,000) / 240 x 2 | 190.42 |

- 190.42 is not itself a row in `saudi-labor-rules.md`. It follows from its convention C3 and test TC-OT-01, both written for an 8-hour day.
- Our product defaults are a Friday and Saturday weekend with 48 hours a week, so **every company that keeps the defaults has a 9.6-hour day**.
- `payroll/src/runs.rs` takes the work days from the company's weekend, not from the employee's own work pattern. An employee on six days in a five-day company is therefore also divided by 288.

## 1. Overtime

| Point | What the source says | Source | Status |
|---|---|---|---|
| Rate | Hourly wage plus 50% of the basic wage | Art. 107(1) [L] | Official |
| Wage | "Wage" alone means the actual wage | Art. 2 [L] | Official |
| Month | 30 days, unless the contract or work regulation says otherwise | Art. 2 [L] | Official |
| Base | Total hourly wage plus 50% of the basic hourly wage | Regulation, Annex 5, clause 11.4 [R] | Official |
| Hours in a day | 6,000 / 30 / 8 = 25; 4,000 / 30 / 8 = 16.67; 25 + half of 16.67 = 33.33 | Ministry guide, printed page 5 [G] | Official guide, not a legal text |
| Divisor for a 9.6-hour day | Nothing found | - | UNVERIFIED |
| Divisor in Ramadan (6-hour day) | Nothing found | - | UNVERIFIED |

The regulation's Art. 22, 22 bis and Annex 1 Art. 29, and the ministry's overtime page [O], repeat the rate and give no divisor.

## 2. Late minutes
- No article gives a formula for the wage of a late minute. Dividing by the day's real minutes is arithmetic, not a quoted rule: UNVERIFIED.
- The model penalty schedule (Annex 1, printed page 39 [R]) adds a wage deduction only to some rows:

| Row | Case | Wage also deducted |
|---|---|---|
| 1 to 5 | Late up to 60 minutes, except row 6 | Not mentioned |
| 6 | Late 30 to 60 minutes and others were held up | Wage of the late minutes |
| 7 | Late more than an hour | Wage of the late hours |
| 8, 9 | Leaving early | Wage of the time away |

- This settles question Q12 in `saudi-labor-rules.md`. Whether a company may deduct the minutes of rows 1 to 5 is UNVERIFIED. Our late deduction is therefore the company's choice, not a legal duty.
- 30 late minutes on 16,850: 29.25 with the 9.6-hour day, 35.10 with 240.

## 3. Five days of 9.6 hours
- Art. 98 [L] gives two alternatives: 8 hours a day under the daily standard, **or** 48 hours a week under the weekly standard. The ministry's page [H] repeats it.
- **Weekly standard:** 5 x 9.6 = 48 is within the limit as the text reads. Overtime is what exceeds the weekly hours (Art. 107(2)). No ministry statement on 9.6 hours was found, so this is a reading of the text.
- **Daily standard:** 9.6 is over the limit. The 1.6 hours a day are overtime, and allowed only in the cases of Art. 106.
- In both: at most 12 hours at the workplace and 5 hours without a break (Art. 101). In the Art. 106 cases at most 10 hours a day or 60 a week.
- All hours on holidays are overtime (Art. 107(3)).
- The contract template asks which standard applies (Annex 5, clause 7 [R]). Our system does not store it.

## 4. Recommended setting
One company setting, "Hours in a day for the overtime rate":
1. **8 hours, or the contract's day when shorter** (default).
2. The contract's daily hours. If that day is longer than 8 hours, the screen says that it pays less than the ministry's example and asks for confirmation.

Confirm choice 2 with a labour lawyer before it is offered to customers. Late minutes get no second setting.

## Sources
- [L] Labor Law, Bureau of Experts: https://laws.boe.gov.sa/BoeLaws/Laws/LawDetails/08381293-6388-48e2-8ad2-a9a700f2aa94/1
- [R] Implementing Regulation and annexes, ministry PDF: source S5 in `saudi-labor-rules.md`
- [G] Awareness guide to rights and duties, first issue 2025, ministry PDF: https://www.hrsd.gov.sa/sites/default/files/2025-12/dlyl-tw-wy-balhqwq-walwajbat-lashab-al-ml-wal-mal.pdf
- [O] Overtime hours, ministry: https://www.hrsd.gov.sa/ar/knowledge-centre/articles/313
- [H] Actual working hours, ministry: https://www.hrsd.gov.sa/ar/knowledge-centre/articles/312
- Not read (connection refused): https://laboreducation.hrsd.gov.sa/en/node/64579, a ministry page on how overtime is calculated. Check it when it opens.
