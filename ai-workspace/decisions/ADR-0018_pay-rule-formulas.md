# ADR-0018 — Pay rules the company edits: formulas as data, with legal limits

**Date:** 2026-12-29
**Status:** ACCEPTED (claude-orch, under the Owner's delegation of 2026-12-11; the Owner approved the editor page on 2026-12-29)
**Cards:** T-0280 S0, T-0251 S2 and S5 · **Law check:** `research/2026-12-29_T-0280_payroll-settings-law-check.md`

## Context
The Owner approved a settings page where a company builds how an amount is worked out from pay items, numbers and operators. Today these
rules are in code. A wrong rule pays people wrongly, so the server must be able to check, explain and repeat every result.

## Decision
1. **A formula is data.** It is an ordered list of parts: a pay item (by its id), a decimal number, `+ − × ÷`, `(` and `)`. The server parses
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
   A settlement takes the rules in force on the last working day, as today, and keeps them from the moment it is sent for approval.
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
