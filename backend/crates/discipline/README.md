# discipline (layer 3, module `discipline`) — T-0124

Discipline (الجزاءات): the violation and penalty table of the work regulation as data, recorded violations with the
investigation, the penalty proposed by the table for the occurrence (earlier violations that have not expired, capped at the last step of the rule),
approval through the approvals engine, and the payroll deduction of approved money penalties.

- `rules` — pure: penalty steps + validation (≤ 5 days' wage, suspension ≤ 5 days), money from the monthly base
  (base / 30, rounded once; the basic salary, or what the company chose, port `PenaltyWage`, T-0280), occurrence, the default table (flagged `needs_verification`).
- `types` — the table per company: seeded on first use, create / edit by HR (recorded violations keep their frozen
  penalty). A company that still has the old default of `absence_11_14_days` (dismissal at the 2nd offence) and never
  saved that row gets the corrected one on the next use.
- `violations` — preview, record (violation + approvals request `discipline_penalty` in one transaction), list / get.
- `decision` — worker job `discipline.violation.decided` (APPROVED / REJECTED / CANCELLED).
- `payroll` — `hold_for_run` / `confirm_run`, called by the payroll module (lines `DISCIPLINARY_DEDUCTION`,
  `SUSPENSION_UNPAID`).
- `case` — T-0142 employee side: charge notice (VIOLATION_RECORDED), one written statement while pending, the
  statement window (`discipline.statement_window_days`, default 5) enforced by the approvals decide guard
  `StatementWindowGuard` (APPROVE refused while open and unanswered), acknowledgement, the case timeline.
- `objections` — T-0142: one objection per approved penalty within 30 days of the notice (official holidays not
  counted), withdraw, decide (ACCEPTED / AMENDED / REJECTED; never the employee, never the recorder; permission
  `discipline.objection.decide`), daily unanswered scan (called by `today::notify::scan`).
- `deadlines` — statement / objection / answer deadlines (holidays from `leave::holidays::official_between`).
- `payroll` also: a penalty under an open objection is carried (`OBJECTION_PENDING`), refunds of money deducted
  above an objection decision are held as `DISCIPLINARY_REFUND` additions and confirmed by the lock.
- `log` — T-0299: every violation in the reader's reach (search, filters, order, counts per state OPEN / CLOSED /
  EXEMPTED / EXPIRED and per category) and the place of one violation in that same list (number, total, previous, next).
- `exemptions` — T-0299: exempt from an approved penalty, with a reason (`discipline.violation.exempt`, never oneself).
  What no run took is given up (`payroll::waive`); a calculated run lets go and is calculated again, a sent run
  refuses (IN_RUN); what locked runs took is kept or paid back as chosen, without what an objection gives back
  already, once, through `DISCIPLINARY_REFUND`. Payroll comes in through the port `PenaltyRuns`.
- `audience` — T-0299: whom a rule applies to (the `approvals` audience), asked when a violation is recorded, previewed or
  reported. A rule has 1 to 10 steps, each the law's or the company's own (`types::reset` goes back to the law's); the
  legal limits of a step hold for both.
- `categories` — T-0299: the categories of the rules with a name in each language, the company's own to rename, add and delete.
- `severities` — T-0327: how serious a violation can be, the company's own list (names, order, on or off; LOW, MEDIUM and HIGH
  are where it starts). Nothing is deleted; `severities::check` refuses an unknown or switched off one on new records.
- Expiry (T-0327): `violations::last_day!` is the one rule of how long a violation counts as an earlier one, `expiry_days` after
  its notice (setting `discipline.violation_expiry_days`, at most the 180 days of Labour Law Art. 68, frozen when recorded;
  NULL = 180). The repeat count, `expires_on` and the state EXPIRED all read it. No money changes.
- Telling (T-0327, setting `discipline.tell_by_task`, frozen when recorded): HR gets a task (catalog event VIOLATION_TO_TELL) instead
  of the notice to the employee. `case::tell` sets `told_at` and starts his days to answer; until then the penalty is not approved
  (EMPLOYEE_NOT_TOLD) and he finds nothing of it, whatever he may do for others (`violations::kept_from`; his request in the
  approvals: `submit_in_untold`; the tasks: `tasks::reach::kept_from`). Rejected before that, he never hears of it. When nobody but
  himself could get the task, the owner gets it; when that is him too, the log says NOBODY_TO_TELL
  and whoever may record on him gets VIOLATION_NOT_TOLD (`case::warn_untold`: at once, and by the daily scan in the last 7 of the 30
  days of Art. 69). The engine asks `case::waits_for_telling` first, so an event handled late opens no task.
- What a money penalty was worked out from (T-0327): `monthly_base` and `base_items`, kept when it is recorded, never worked out later.
- `reports` — T-0299: what a manager reported (`discipline.violation.report`), approved by its own request `violation_report`
  before it is a violation. The person it is about learns nothing of it until then, in the approvals neither
  (`subject_told: false`). Returned, who sent it changes it; approved, the worker records the violation in his name.
- `attachments` — T-0299: the files of a violation (`owner_type` `discipline_violation`), the answer to `files`.
- `demo` — three synthetic violations + four employee-side cases (local demo only).

Tables: `discipline_violation_types`, `discipline_violations` (migration 0022), `discipline_violation_responses`,
`discipline_objections` (migration 0030), `discipline_exemptions`, `discipline_reports`, `discipline_counters`
(migration 0182), `discipline_categories` (migration 0185), `discipline_severities` (migration 0191). API: `/v1/discipline/*`, `/v1/me/violations/*`.
