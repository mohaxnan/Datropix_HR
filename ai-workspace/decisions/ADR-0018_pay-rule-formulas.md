# ADR-0018 — Pay rules the company edits: formulas as data, with legal limits

**Date:** 2026-12-29
**Status:** ACCEPTED, amended 2027-01-01 (last section; where it differs, the amendment holds) (claude-orch, under the Owner's delegation of 2026-12-11; the Owner approved the editor page on 2026-12-29)
**Cards:** T-0280 S0, T-0251 S2 and S5 · **Law check:** `research/2026-12-29_T-0280_payroll-settings-law-check.md`

## Context
The Owner approved a settings page where a company builds how an amount is worked out from pay items, numbers and operators. Today these
rules are in code. A wrong rule pays people wrongly, so the server must be able to check, explain and repeat every result.

## Decision
1. **A formula is data.** It is an ordered list of parts: a pay item (by its code), a decimal number, `+ − × ÷`, `(` and `)`. The server parses
   the list into a tree and works it out itself. No text is run, no script, no database expression. At most 60 parts and 10 levels of brackets.
2. **The company edits the base only.** The rest of the rule is fixed per kind and shown under the base: "base ÷ days × number of days",
   "base ÷ days ÷ hours × hours". The company cannot remove the days, the hours or the quantity.
3. **What a formula may use:** fixed earnings of the employee and the full wage. "Full wage" is the actual wage: basic, every fixed allowance, and
   commissions and similar items that belong to the wage; the comparison per employee in point 6 always uses it. An item worked out from attendance, or another formula's
   result, is not offered, so no circle can exist. An item in use by a formula is not deleted.
4. **Refused at saving, by the server as well as the page:** ending with an operator, two items without an operator, open brackets, a division
   by a constant zero. When a division by zero or a negative base appears for one employee, that employee's line is stopped with a named
   problem; it is never paid as 0 in silence.
   This comes before the raise to the limit in point 6, and a run with a stopped line cannot be sent.
5. **Money:** worked out exactly (decimal fractions, not floating point); rounded once, at the end of the line, to the halala.
6. **Legal limits, checked twice.** At saving, a rule that can never be legal is refused with the legal rule shown. In the calculation the amount
   of each employee is compared with the limit, because one formula can be legal for one person and illegal for another. What is
   paid is raised to the limit and what is deducted is lowered to it; the line says so. The company cannot switch this off.
7. **Versions.** A formula belongs to the company or to one pay group (the group wins). A change marks every run that was not sent for a new
   calculation. A sent run keeps its rules. A run that was ever locked keeps the rules it was locked with, also after a reopen. A run
   returned before locking takes the rules now in force, and the approver sees which ones changed.
   A settlement takes the end-of-service rules in force on the last working day. A formula of pay keeps no dates, so the one in force
   when the settlement is calculated, for the last time at the sending, counts. Both stay from the moment it is sent for approval.
8. **Explained:** the line on the payslip and in the run shows the sentence of the rule and the values used.

## Limits decided from the law check
| Setting | What we offer |
|---|---|
| End of service, leave balance and leave pay, Art. 77 | Full wage or higher. Only commissions and similar variable items may be left out of end of service, with a recorded agreement (Art. 86). Basic only is refused for somebody who has other fixed allowances. |
| Overtime | At least full wage ÷ 30 ÷ 8 plus 50 % of basic ÷ 30 ÷ 8 per hour; a shorter real day raises it |
| Absence, unpaid leave | Any base up to the full wage. A day never costs more than full wage ÷ 30, and all days of a month together never more than the month's wage (test: 31 days absent in a month of 31) |
| End-of-service rates, resignation fractions, Art. 77 minimum | The lowest values in rows 1b and 3 of the law check; higher is allowed |
| Sick leave | No formula: the steps of Art. 117, or better |
| Part month (joiner, leaver) | Calendar days (today's rule), or the higher of calendar days and ÷ 30; never above the full wage. ÷ 30 alone is not offered before the lawyer answers |
| Lateness, early leave | The same bases, never more than full wage ÷ 30 ÷ the real hours of the day, for the minutes really lost. Lateness up to 60 minutes is off for a new company until the lawyer answers |
| Missing punch | No amount of its own. It is an issue on the sheet until it is settled as absence or lateness |
| Penalties | Stay in the discipline module with its caps; no payroll formula makes one |
| Calendar days or 30, for the value of a day | Both offered. With calendar days a deducted day is divided by at least 30 and a paid day by at most 30 |
| Hours a day | One number per policy. Overtime uses it up to 8, lateness uses the real day |

## Consequences
- T-0251 S2 and S5 build this engine; T-0280 S3 is its page. A small ready library may parse decimals; the parser of this short list is ours.
- Points marked "lawyer" in the law check are not offered before an answer. Where one exists today it stays as it is for the company that has it, and is
  settled before an external customer.
- A free text formula, conditions (if / then) and formulas over other formulas are out. They need a new ADR.

## Amendment 1 — 2027-01-01
By claude-orch, under the same delegation. Reason: the rules that companies really use hold a condition, day variables and a setting per pay group; the first version was too
narrow for them. The legal limits stay. Points 5, 6 and 8 stay word for word.

| No. | Replaces | Now |
|---|---|---|
| 1 | Point 1, the parts | A part is: an item (by its code, which never changes and never goes to another item), a system variable (by key), a decimal number, a text value from a fixed list, TRUE or FALSE, `+ − × ÷`, a minus before a value, `= < <= > >=`, `(`, `)`, `,`, or a function: IF, AND, OR, NOT, MIN, MAX, ROUND, ROUNDDOWN, ROUNDUP, FLOOR, CEIL, ABS, MOD, SQRT. Kinds are checked at saving: a text is only compared with `=`, a condition is true or false, the result is a number. IF works out only the branch it takes. SQRT is worked out to 12 decimals. It is still a parsed tree: no text is run. |
| 2 | Point 1, the size | What a person types in a base: at most 60 parts and 10 levels of brackets. A whole stored formula, frame included: at most 400 parts and 12 levels. |
| 3 | Consequences, last line | Conditions are supported by the engine and in stored formulas. The page's editor offers `+ − × ÷ ( )`, numbers and items; the editor of a whole expression offers the functions too. Free text that is run as code stays out. |
| 4 | Point 2 | An item worked out from attendance or leave has a frame, stored with it and shown, and the company edits its base. An allowance has no frame: its whole expression belongs to the company. System variables: days_in_month, working_days, vacation_days, days_type, hours_in_day, hours, days, value, multiplier, rate, fixed_amount, full_package, basic_salary. The variables of the frame are not offered in the list of the base. |
| 5 | Point 3 | A formula may use the full wage and every active allowance. In an item's own formula its code means the amount entered for the employee, not the result. An allowance with a formula may be used by another one; a set of formulas that forms a circle is refused at saving, for the company and for each group. The form of an allowance does not offer the full wage. An item used by a formula in force is neither deleted nor switched off. |
| 6 | Limits, overtime | The base is any the company chooses, basic only included. The amount of each employee is compared with full wage ÷ 30 ÷ 8 plus 50 % of basic ÷ 30 ÷ 8 an hour (a shorter real day raises it) and raised to it; the line says so. Editing the whole expression is a company switch, off at the start, under the same floor. |
| 7 | Limits, absence, lateness, calendar days | days_in_month is the real number of days or 30, by the company's setting. The result is then compared with the limit: a deducted day never more than full wage ÷ 30, a paid day never less. The caps of the month stay. What must be repaired before calendar days are offered: T-0280. |
| 8 | Limits, missing punch | A switch and a base like the other attendance deductions. `days` counts only the cases a person settled as not worked; an open case costs nothing. Never counted together with absence or lateness of the same day; never more than full wage ÷ 30 a day. |
| 9 | Limits, penalties | The discipline module decides the penalty and its number of days; payroll prices the day with the base of the item. The caps of Arts. 66 to 71 are checked on the amount. |
| 10 | Limits, sick leave | The base may be edited. Frame: base ÷ days × value × multiplier, where value and multiplier come only from the steps of Art. 117. Never more than 0 in the first 30 days, 25 % of full wage ÷ 30 a day in the next 60, full wage ÷ 30 a day in the last 30; nothing on an official holiday. |
| 11 | Point 4, addition | A formula may start with a minus or an open bracket. A result below zero for one employee still stops that line. Every refusal is made by the server as well as the page. |
| 12 | Limits, part month, addition | An allowance with a formula is paid by its formula. One with a fixed amount follows the company's setting: by days (today's rule, stays the start value) or whole. |
| 13 | Point 7, first sentence | Switch, payment way, way of working out and formula of an item are one setting with one version, for the company or for one pay group (the group wins); loan policy and types for the company or one legal entity. The rest of point 7 stays. |

## Amendment 2 — 2027-01-01: which housing amount counts
The housing allowance stands in the contract and may have a formula, for the company or a pay group. The amount stays in the contract; the formula says what a month pays. What the contract grants is owed, so the
formula can raise housing and never lower it. Written by claude-backend with T-0280 S3b on the order of claude-orch, who accepts it with the review; where the facts left a choice, it is the one that never pays less than before.

| For | The housing amount that counts |
|---|---|
| The run | The formula's result, at least the contract's amount for the days paid. A lower result is raised to it and the line says so (point 6). Who has no housing in his contract gets none from a formula |
| Full wage: day, hour, overtime, absence, unpaid leave, the limits measured on it | The result of the same formula for a full month, at least the contract's amount |
| Social insurance | The contract's amount. A formula does not move the insured wage |
| End of service, leave balance, notice, Art. 77 | The result for a full month: our law check says the last actual wage is the lowest base. At least the contract's amount. Done with T-0280 S4a (`eos::wage`, `payroll::full_month`) |
| Loans: the wage that the limit of a loan is measured on | The contract's amount |
| Leave taken inside employment | Nothing of its own: the month goes on being paid, housing by the first row |
| A formula that cannot be worked out, or gives less than zero | Stops the line and the sending, as for every allowance. It is not raised in silence |

Housing has no switch: what a contract grants is not switched off. Open, for the lawyer: when a formula pays more than the contract month after month, whether the insured wage
must follow it. Until then a company that wants it to follow writes the higher amount in the contract.

Not part of the ADR, decided the same day: a company may have a deduction that it enters by hand under the name of an automatic one (absence, social insurance). It is saved with a
warning and marked "entered by hand", it keeps its legal basis, and it is never matched with the automatic item.
