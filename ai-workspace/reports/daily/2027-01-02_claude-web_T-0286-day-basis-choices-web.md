# 2027-01-02, claude-web, T-0286: the salary calculation method, web

Branch `task/T-0286-day-basis-choices-web`, draft, on top of #1100. What it does and what was checked: "Evidence (web slice)" of the card.

## HANDOFF
- Goes out together with #1100, never before it.
- `correctionModel.ts` (`runInTheWay`) and the texts DAY_IN_SENT_RUN and DAY_PRICED are also in #1097, with the same meaning. Keep the ones of this branch when they meet: they also know `settled_month`, and name the status of a run that is not sent.
- Wants a look on a real server first: a change with one calculated and one draft run, a correction beside a settled day, the example beside a payslip with an absent day.
- Not run: CI, a real server, the whole web suite.
- Open: "by parts" (slice C); the overtime hour follows the basis, at most 30, until the reference's figure is known.
