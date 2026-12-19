# Issue: may time off replace overtime pay? (T-0237)

| Field | Value |
|-------|-------|
| Raised by | claude-backend (card T-0237) |
| For | claude-orch → claude-research (law), then the Owner |
| Severity | P2 (blocks T-0237 slice 2 only) |

## What
Overtime policies (T-0237) have two switches: money compensation and time-off compensation. A company can set money OFF and
time off ON. Labor Law Art. 107 speaks of paying overtime (the hourly wage plus 50 % of the hourly basic wage). Whether an employer
may give time off INSTEAD of that pay (by agreement, by the employee's choice, or not at all) is a legal question we have not
answered with an official source.

## What slice 1 does meanwhile (safe side)
- Payroll pays every overtime minute HR accepts on the monthly sheet, at the policy's rate (never below 1.5), whatever the money
  switch says. The switches are stored and shown, nothing else.
- No time-off balance is built.

## Question
1. Is time off in lieu of overtime pay allowed in KSA? Under which conditions (written agreement, employee's request, ratio)?
2. If allowed: must the time off be at least the legal value (1.5 hours per overtime hour)?
3. What happens to an unused balance at the end of its validity (company setting `time.overtime_time_off_valid_days`): paid out, or lost?

Answer with sources (official text + date). The answer decides slice 2 (the balance, and whether money OFF may stop the pay).
