# leave (layer 3) — T-0118

Leave types per Saudi labour law **as data**, public holidays, balances with accrual from the hire date, and leave
requests that run through the `approvals` engine. Migration `0017_leave.sql`.

| Module | What |
|--------|------|
| `law` | the Saudi defaults (18 statutory types, T-0178: annual 21 → 30 after 5 years, sick 30/60/30 tiers, marriage 5, bereavement 5, brother or sister 3, paternity 3 within 7 days, maternity 84 + unpaid extension, newborn care 30 + 30, Iddah 130 / 15 + unpaid extension, hajj 10–15 once after 2 years, exam and unpaid exam with 15 days notice, dialysis, unpaid; holidays 2025–2027), the statutory floor (`below_floor`), the product readings of the open legal questions Q-L1..Q-L6 as named constants, and the pure arithmetic (accrual, working days, sick tiers, the sick days of a payroll month per tier) — unit-tested |
| `events` | the event a leave belongs to (`leave_requests.event_date`, T-0178): date rules of one request, and the rules that read the employee's leaves of the same birth or death (maternity limit and mandatory weeks, extensions, newborn care) |
| `types` | the company's leave types; a law change = a new version row (`effective_from`) |
| `holidays` | public holidays as date ranges (`holiday_date` = first day, `end_date`, at most 60 days) with names, description, status PROPOSED / CONFIRMED and scope: the whole company or chosen work locations / areas / org units (an org unit covers its sub-units); `extends_probation` stored only (S3, T-0211). Seeded PROPOSED; add / edit (PUT) / delete; the readers apply only the CONFIRMED holidays of the employee (T-0254 S4, migration 0093) |
| `balances` | accrued / adjustments / used / pending / available, hundredths of a day; opening-balance adjustments |
| `entitlements` | the company's annual entitlements (days a year, upgrade by service for all or an audience, one default) and the one each employee holds from a date on; recalculate with a preview (T-0252 S1, migration 0081) |
| `requests` | submit (leave row + approvals request in ONE transaction), get, list, day count, `me` |
| `team_calendar` | the team leave calendar (T-0254 S5, `GET /v1/leave/calendar?from=&to=`): the PENDING and APPROVED requests that touch a date range (at most 62 days) of every employee the reader's `leave.request.read` covers, and his own; earliest start first, paged like every list. Reach = the decision of a read of one employee (`people::directory::subjects_of` for the employees with a leave in the range, read together, against `Grants::covers`; a company-wide grant reads no subject). The requests pass `requests::hide_private` (the masking of the list) BEFORE the type names are read, so a masked one carries `private` / "Leave" and nothing of its type. Sends only what a calendar shows: employee (`EmployeeRef`), type code and names, dates, counted dates, half, `days_x100`, status, request id |
| `window` | the date window of a request: days before / after today its start may lie (settings `leave.request_max_past_days` / `leave.request_max_future_days`, default no limit; a type version may have its own, -1 = none); outside it only `leave.request.outside_window` with a reason, audited (T-0254 S1, migration 0087) |
| `counting` | the days a leave counts: a type counted in working days counts the employee's own work days (his published schedule through `attendance::book`: temporary › standing › org unit › company default pattern), a date no schedule covers follows the company weekend, holidays never count; the holidays are the CONFIRMED ones of the whole company and of his own work location, its area and his org units (T-0254 S4); the counted dates are stored on the request at submit (`leave_requests.counted_dates`, T-0254 S2, migration 0091); a roster change never counts a request again |
| `half_day` | half-day leave (T-0253 S1, migration 0112): the company setting `leave.half_day_enabled` (off by default) and the type version's `half_day_allowed` (annual leave and company types only, no event date, paid in full until S2) both allow it; a request with `day_part` FIRST_HALF / SECOND_HALF is ONE date, its clock window comes from the employee's published shift of that day (`window_of`: one work period is cut at its midpoint, two periods are the two halves; no shift, an open pattern or three periods are refused with a reason) and is stored with the request (`part_start_minute` / `part_end_minute`, minutes from the midnight of the date); it takes 50 hundredths of a day: `leave_requests.days_x100` (generated: 50 for a half, else `days` x 100) is the ONE figure every balance, year end, yearly limit, cancel and report reads, while `days` stays the number of counted dates. A half overlaps a whole-day leave and the same half, never the other half (also a partial unique index). Read by attendance and payroll since S2 part A: `calendar::LeaveCalendar::approved_leave` gives each span its half (`LeaveSpan.half`), `payroll::unpaid_days_x100` counts unpaid leave in hundredths of a day (50 a half, two halves of a date = 100) and `payroll::unpaid_day_x100_at` says what one date took at a moment. The confirmed monthly sheet does not store a half yet (part B), so the company switch stays refused and a type must still be paid in full |
| `recount` | a holiday added, edited or deleted counts again the WORKING-day requests on its old and new days: PENDING ones get the new `days`, `counted_dates` and one-rate pay share (audited `leave.request.recount`; one that would count 0 days is left and told), APPROVED ones are only listed in the edit answer (T-0153 changes them). The approvals facts keep the count of submit (T-0254 S4) |
| `approval_check` | the approvals decide guard: the last APPROVE of a PENDING request of an ACCRUAL type is refused (409 `request_id` INSUFFICIENT_BALANCE) while the balance, its own days counted, is below zero, checked as submit checks it; its days may have grown since submit through a recount (T-0116 q736-1). Wired in `bins/api` |
| `tiers` | the leaves with pay tiers as stored, and the sick year of a day; the only reader of them (T-0228) |
| `decision` | worker job `leave.request.decided`, subscribed to `request.approved/rejected/cancelled`: status + `used` (idempotent) |
| `cancel` | HR takes back an approved leave: preview and cancel, with a reason (T-0221) |
| `changes` | what follows an approved leave (T-0153, migration 0184): cancel, early return, extend, confirm the return, each a request of the approval type `leave_change`. Who may send what is decided only in `allowed` (it fills `follow_ups` of a leave and refuses the rest); what a change does only in `outcome`; the leave stays as approved until the last approval |
| `change_decision` | the check at the last approval of a change (409 `request_id` LEAVE_CHANGED, LEAVE_OVERLAPS, INSUFFICIENT_BALANCE, PAYROLL_LOCKED, SETTLED) and the worker job `leave.change.decided`, which applies it once: final dates, the version before kept as a closed row (`history_of_leave_id`), balance, differences of a confirmed sheet, audit. It holds the pay runs with a changed day for every type (409 PAYROLL_BUSY = the job runs again) and looks again for a locked one: for sick leave the leave stays, the change is closed with `not_applied` and HR, who asked and the employee are told (LEAVE_CHANGE_NOT_APPLIED). A change somebody else asked for is told to the employee (LEAVE_CHANGED, LEAVE_CANCELLED) |
| `returns` | who is not back yet (`GET /v1/leave/not-back`, a list and never an absence), and the hourly job that sends the confirmation at the first punch after a leave. Company settings: `leave.return_confirmation_required`, `leave.return_confirmation_types` (default annual), `leave.follow_up_days` (default 2) |
| `privacy` | who sees the real type of a private leave: the employee herself and the holders of `leave.paper.open` with her in scope; everyone else `private` (T-0247) |
| `demo` | synthetic demo data (bin `demo-seed-leave`, local only) |

- First use seeds the company's data (`ensure_setup`): 18 statutory types, the holidays, the approvals type `leave` with the
  default chain direct manager (3 days, escalate) → `hr_admin`. A company that used leave before T-0178 gets, once, every default
  code it lacks, and ONE new version from today of marriage / bereavement / paternity / exam that adds the event rule, window,
  notice and law reference (guard: a version with `law_ref`). Existing versions are never changed (migration 0073).
- Statutory floor (T-0178 R9): a new version of a statutory type below the law is refused with `BELOW_STATUTORY_MINIMUM` per field;
  `GET /v1/leave/types` sends the `floor`. T-0178 fields omitted in a new version are kept from the version before.
- Private types (newborn care, Iddah, dialysis, a type the company made private; T-0178 R8, T-0247): outside the employee and the
  holders of `leave.paper.open` with her in scope (the circle of the paper) a leave shows as code `private` ("Leave"). One rule in
  `privacy` (a code is private when ANY version is; the private codes read once per request, the circle once per employee), used on
  every read path: `requests::get` / `list` / the answer of `submit` (also nil type id, no event date, no note), the facts of its approval
  request (written so at submit), the cancellation preview and answer, the balances (a reader outside the circle gets no row of a
  private type), the answer of a balance adjustment, a person's first page (`absences::overlapping_for`), the Today board
  (`absences::overlapping`, `private` for everyone), the leave report (`reports`: no row, one folded total), and attendance through
  `AbsenceCalendar::leave_mask` (roster, attendance days, the monthly sheet and its files and differences). The real code stays in what
  is stored, in the audit log and in what payroll reads (`calendar` spans, `payroll`); the employee herself sees it everywhere.
- HR-only types (`self_service` false, Iddah) are refused to the employee herself (`HR_ONLY`) and left out of `me.requestable_types`.
- People data only through `people::directory` (facts, scope subject, user link) and, for the names on the team calendar, `people::insights::employee_refs`. The approvals engine gets the
  `PeopleDirectory` (subject = employee; manager chain = managers' users).
- Carry-over cap (T-0118b) = company setting `leave.annual_carry_over_max_days` (default 30, 0–366): at the end of
  every completed SERVICE year (hire date + k years) annual days held above the cap are forfeited
  (`forfeited_x100` on the balance). Approved requests count in the service year they start in.
- Taking back (T-0221, `leave.type.manage`, never one's own): APPROVED → CANCELLED with who, when and why (migration 0048);
  `used_x100` gets its days back, all else is computed from APPROVED requests. Refused when a day is in a LOCKED pay run:
  the port `cancel::PayRuns`, implemented by payroll; a composition root that forgets it gets an error, never a cancel.
- Annual entitlement per employee (T-0252 S1, migration 0081): the company's list `leave_entitlements` (21–366 days a year,
  optional upgrade by service from the N-th anniversary of the hire date, for every holder or for an `approvals` audience;
  at most one default; never below Art. 109: 21 days, and 30 from an upgrade at 5 years or later) and the dated rows
  `leave_employee_entitlements` with the terms COPIED when written (the upgrade only when its audience admitted him then),
  so a change of the list never rewrites a past balance. The annual balance earns, from each row's date on, its days a year
  raised to the law's 21 / 30 for the service on that day (`law::RateSchedule`); before the first row, or without one, by the
  type version as before. Assign (`leave.type.manage` on the employee; `BELOW_STATUTORY_MINIMUM` when the terms are below the
  law on the date) and recalculate (one employee, or everyone with company-wide `leave.type.manage`): every employee moves to
  the current terms of his entitlement, or of the default when he has none or his is switched off; the preview lists every
  change with the available annual balance before and after; recalculating computes the same again and stores it, one audit line each.
  Not yet: a group an upgrade audience names is not registered as a group use (T-0116).
- Sick year (T-0228, Art. 117): 12 months from the first sick day; the next starts with the first sick day after it. `law::tier_days` gives every
  sick day its year and place, out of ALL leaves since the first one: never read them with a date limit. Balance, request and payroll use it.
- Weekend = company setting `work.weekend_days` (tenancy); WORKING types skip weekend days and holidays.
- Holidays (T-0254 S4): `calendar::LeaveCalendar::holidays` (attendance's port) = the CONFIRMED holidays of the whole company; `holidays_of`
  adds those of each employee's places (people read only when a scoped holiday exists). `holidays::official_between` (discipline and custody
  deadlines), the sick tiers (`tiers::DaysOff`) and the paid share of a sick day (`payroll`) still read the company's holidays only.
- The paper of a request (T-0208, `paper`, migration 0050): `leave_types.paper_after_days` = required from more counted days than
  this on (0 always, NULL never; versioned like the rest of the type). It is sent before the request (`unsent`, crate `files`)
  and taken over with it, or added later while the request is PENDING or APPROVED. Everyone who sees the request sees
  ATTACHED / BEING_CHECKED / UNUSABLE; name and content are for the employee and for `leave.paper.open` (HR). Only HR removes one.
- Permissions: `leave.request.read` (everyone, scoped on the employee), `leave.request.submit` (everyone, self),
  `leave.request.submit_on_behalf` (HR), `leave.type.manage` (hr_admin), `leave.paper.open` (HR; the paper of a request, T-0208), `leave.request.outside_window` (HR; a start outside the request window, with a reason, T-0254). Approvals permissions apply as well.
- Tests: `cargo test -p leave` (unit + `tests/leave_db.rs` on a real PostgreSQL; the team calendar: `tests/team_calendar_db.rs`).
