# attendance (layer 3, module `time`) — T-0120, T-0144, T-0149, T-0256

Shifts and work patterns, punches, the judged day, corrections through the `approvals` engine, the monthly summary and the
monthly attendance sheet with its daily issues board. Migrations 0019, 0033, 0039, 0042 (the sheet) and 0084 (ready days).

| Module | What |
|--------|------|
| `shifts`, `patterns`, `book` | work patterns and who has which one on a day (temporary › standing › org unit › default) |
| `roster`, `rules` | draft → publish, my schedule; special cases (punch exemption, exemption from deductions alone, Ramadan hours); a change is checked against past days, locked months and confirmed sheets on the days it changes only (`rules::changed_days`, T-0289) |
| `punches` | by hand (with an optional note) and from a CSV file; `any_punch` for payroll |
| `compute` | pure: punches + pattern + leave → one judged day, and the totals of days |
| `report` | `compute` = the days of many employees in one transaction (payroll uses it too); summary; own days |
| `now` | where one person is at this moment (T-0210): today is never an absence before the working hours are over |
| `zones` | the time zone a person's days are read in: his work location's own zone, else Saudi time (T-0249 S2, hardening #709) |
| `corrections`, `decision` | a correction request and the worker job that applies the approval (also of a short absence and of an overtime request) |
| `short_absence` | hours away inside a work day: ask, look ahead, take back (below) |
| `overtime_request` | overtime asked for before or after the work (below) |
| `trips` | the days of approved business trips (T-0270, migration 0173): no punch is asked for on them, as for an exempt employee; the trip itself belongs to payroll |
| `outside` | punches outside every punch window: listed for HR, used for a day only after HR accepts them (below) |
| `half_leave` | a half-day leave on a judged day: `day_leave` is the one question every reader of approved leave asks (below) |
| `sheet` | the monthly sheet (below) |

## The judged day
- One punch is a **missing punch**: no early leave and no short hours are counted on an hours-per-day pattern (T-0149 F5).
- An hours-per-**week** pattern is judged in the month in which the week **ends** (T-0149 F4). `report::compute` therefore reads
  from the Sunday before the first day and drops those days. A week that began before the range counts only if all seven days were
  his and on such a pattern. A week with a missing punch is not judged.
- `time.late_rounding_minutes` rounds the late minutes of a day down; `ComputedDay::exact_late_minutes` keeps the exact ones.

## Half-day leave (`half_leave`, T-0253 S2 part A, no migration)
`LeaveSpan.half` (part + the stored window in minutes from the midnight of the date) comes through the port. `half_leave::day_leave(leaves,
employee, date, plan)` answers for one day: `whole` (a leave day), or `half` + `away` (the hours of the leave half).
- **Judged**: the stored window must be exactly a half of the day's present plan (`DayPlan::halves()`: fixed times, one period cut at
  its midpoint or two periods; the same function `leave::half_day::window_of` stores with). Then `compute_day` gets the hours as
  `DayFacts::leave_half` and judges the other half only: no late, early leave, short hours or absence for the leave half; the leave half
  takes its share of the scheduled minutes and of the unpaid break; overtime after a target counts against the target of the half; a
  flexible start does not begin again after a first half on leave. It is kept apart from a short absence (`DayFacts::away`):
  `excused_minutes` are only what short absences cover beyond the leave half.
- **Not judged** (`HalfLeaveDay::judged` false): the window is no half of the plan any more (the shift changed after the approval), or the
  day is an open pattern, a rest day, three periods or without a plan. The day stays a whole leave day: nobody is late or absent by hours
  he was told were leave. The leave still costs its half day.
- Two halves on one date, or a whole-day request beside a half = a whole leave day. A holiday wins over both.
- No punch on the worked half: status ABSENT, and `half_leave::absent_x100` = 50 (payroll charges half a day). The totals of a range
  say the same in `AttendanceTotals.absent_x100` (`add_beside`); `absent_days` still counts that day as one.
- Readers: `report::compute` / `compute_judged` / `employee_days` (the day carries `half_day_leave` on the wire), `now` (inside the leave
  half and not at work = on leave), `punch_reminders` (the moments of the worked half only), `outside` (the punch windows move as for an
  absence), `short_absence` (only the worked half can be excused), `overtime_request` (allowed on a judged half), `roster` conflict check
  (warns only for a whole leave day). Roster cells and their counters still show the day as leave.
- **The monthly sheet is part B**: `report::compute_days` (the sheet's reader) still takes a half-day leave as a whole leave day, because
  `time_sheet_days` stores no half yet (migration 0123). `tenancy::settings::HALF_DAY_ATTENDANCE_READY` stays false until then, so no
  company can switch half days on.

## Short absences (`short_absence`, T-0207, migration 0051)
- A request of hours on ONE work day (type `short_absence`, default path: the direct manager). Rights: the two of corrections; taking an
  approved one back: `time.sheet.manage`, or the employee himself before it begins.
- `compute::Away` takes approved hours out before lateness, early leave and missing hours are judged, with the grace of the pattern for the
  rest. `ComputedDay::result` stays WITHOUT them (the attendance pages read it); `ComputedDay::with_absence` has them: the sheet reads it, and
  payroll through `ComputedDay::settled`. Only the check of a pay run sent before T-0149 part 3 still reads `result`: do not move them into it.
- A day without any punch stays an absence. A day settled this way keeps its POLICY row, with `excused_minutes` and `short_absences`.
- Excuse policy (T-0237 slice 2, migration 0111): the request has a `kind` read from its hours and the schedule (`kind_of`: LATE_ARRIVAL /
  EARLY_LEAVE / MID_DAY) and a `reason_kind` (PERSONAL / WORK, asked). `check` resolves the employee's EXCUSE policy
  (`policies::excuse_for`) and `policies::excuse_verdict` judges: kind allowed, reason allowed, how far back, minutes a day, requests and
  minutes a month, each reason kind counted alone over waiting + approved requests (`usage`; rows from before 0111 count as PERSONAL).
  Refusals: 400 for what never fits (NO_POLICY, KIND_NOT_ALLOWED, REASON_NOT_ALLOWED, TOO_FAR_BACK), 409 with what is left for a limit.
  A company with no excuse policy at all (`Resolved::Builtin`) keeps the behaviour before policies. Hours that fill the day are refused.
- The whole day (T-0237, `whole_day`, kind FULL_DAY): asked for as such, without hours; one of a day, with nothing else beside it; refused on a
  pattern of hours per week (a day of it has no hours of its own). Approved (`whole_days`): the day without a punch stays ABSENT with
  `DayResult::absence_excused`: no deduction (`half_leave::absent_x100` = 0), no row to answer, no reminder, no leave balance. A leave on the day
  wins. Allowed or taken back after the month was confirmed: a difference for HR.
- Whole lateness (T-0237, `ExcuseRules::whole_lateness_over_grace`): on the days from `whole_lateness_from` the plan of an employee counts
  lateness beyond the grace from the start of the period, whatever his pattern says (`policies::whole_lateness`, read in `compute_days_inner`, so
  the attendance pages, the sheet and payroll agree). A switch-on counts from today, a switch-off keeps the earlier days
  (`whole_lateness_before`), a day back is refused where a confirmed sheet has such a day. Who the policy covers and the order of the
  policies are read as they are now: on a confirmed day that is a difference at most, never another number.
- Effect (`effect_of`): the day and the month computed twice, as they stand and as if approved (`report::compute_days_as_if`): absent,
  late / early / short minutes, allowed and deducted minutes (`ShortAbsenceDayFigures`). Only a day that is over has figures. Shown by
  the preview, stored in `time_short_absences.effect` at submit, live on a waiting request, and written again by the decision job at the
  engine's decision time (`approvals::requests::decided_at`), in the same UPDATE that decides it. After that the database refuses any
  change of `effect` (trigger `time_short_absences_check_status`, replaced in 0111). Minutes only: the money of a deduction stays in payroll.
- Limit: `time.short_absence_month_minutes` (0 = none) and `time.short_absence_over_limit` (WARN / STOP), counted over waiting and approved
  ones of the month under one advisory lock per employee.

## Overtime requests (`overtime_request`, T-0207, migration 0064)
- The minutes of ONE day (type `overtime_request`, default path: the direct manager). Rights as for short absences; the employee takes an
  approved one back before its day. One waiting or approved request a day (unique index).
- **It never pays.** Payroll reads `overtime_accepted_minutes` of the sheet and nothing else of it. An approved request only changes what HR
  is offered (`offered`: the smaller of approved and worked); any other number needs a reason. Do not let payroll read the table: that
  would be a second way for the same hour.
- The approved minutes are a fact of the OVERTIME row (`days::Facts::requested`), so an answer ends when its request comes or goes. On a
  confirmed day `value_after` asks `answer_holds`: an approval that offers no more than was accepted, and a withdrawal where nothing was
  accepted, are no difference. The confirmed day keeps `overtime_requested_minutes` for that.
- Refused where overtime is never counted (`rule_of` follows the cases of `compute_day`: change both together).
- Since T-0237 also refused by his overtime policy (`OvertimePolicyProblem`, in the preview as `policy_problem` beside `problem`, so the
  web's exhaustive map of `OvertimeRequestProblem` stays valid).

## Flexible start, check-out window, punches outside the windows (`compute`, `patterns`, `outside`, T-0255 slice 1, migration 0117)
- **Flexible start** (`time_shifts.flexible_start_minutes`, 0-360, 0 = fixed): the period start is the earliest start, start + minutes
  the latest. The end moves by the minutes between the start and the check-in that he owes, at most the flexible minutes
  (`DayPlan::moved_minutes`), so the required hours stay the same. Minutes an approved short absence covers are NOT owed (review of
  #877: they came back as early leave and were deducted), and minutes after the latest start are late, not owed a second time. Late is counted after the latest start (the late grace after it too);
  leaving before the moved end is `early_leave_minutes` (with the early-leave grace), not `short_minutes`; UNTIL_END, overtime AFTER_END
  and the day window follow the moved end, and the check-in cut-off is counted from the latest start. Only a FIXED day with ONE period
  moves (`DayPlan::flexible_minutes`); `normalize` refuses it on a pattern with several periods on a day (`ONE_PERIOD_ONLY`) and on an
  OPEN pattern (`OPEN_PATTERN`). A check-in before the earliest start moves nothing.
- **Check-out window** (`check_out_opens_before`, 0-720, NULL = no limit): minutes before a period end from which a punch can be its
  check-out. Together with `check_in_closes_after` it leaves hours that belong to neither window (`DayPlan::gaps`, both ends exclusive);
  a pattern without both limits has none, so every older pattern is judged as before. An approved short absence moves both windows
  with it: the check-in window is counted from the end of an absence that covers the start (`back_from`), the check-out window opens
  before the start of an absence that runs to the end (`leave_from`). `window_place` takes the absences of the day, so the list and
  the judged day (the one WITH absences, `ComputedDay::with_absence`) use one rule. The now view (`now.rs`) reads today's approved
  absences for the same reason: the punch he comes back with is his check-in there too.
- **Nothing is dropped and no flag is stored.** A punch is "outside" when no day of the employee has it in a window
  (`compute::window_place` over the days around it): `OUTSIDE_DAY` (between two days) or `BETWEEN_WINDOWS`. `outside::list` reads that
  from the schedule each time, so a wider window or another roster clears the flag by itself. `outside::outside_of` decides: a work
  day that has it in a window uses it; else a work day whose windows it is between asks for it, also when a day off has it in its
  calendar day (a night shift before a rest day); else a day off that has it reads it as rest-day work. An ACCEPTED punch stays in the
  list whatever the schedule says later (`reason` null once a window has it), so HR can always take it back.
- **Accepting** (`outside::accept`, `time.punch.manage` covering the employee) writes one `time_punch_acceptances` row: the punch and
  the work day (its local date or the day before). The punch is never changed. `AcceptedPunches::day` then gives it to that day and
  takes it out of any other day; `DayFacts::accepted` lets it pass both window rules. `report.rs` and `now.rs` are the only two places
  that cut the punches of a day: both go through `AcceptedPunches::day`, and a third one must too. Taking it back deletes the row.
  Both are audited (`time.punch.accept_outside` / `time.punch.unaccept_outside`: ids, the instant, the day) and call
  `sheet::fact_changed` with cause PUNCH: on a confirmed month the day becomes a difference, like a punch entered by hand.
- Two requests at once: the unique key (company, punch) lets one in, the other answers 409 `ALREADY_ACCEPTED`. There is no row lock on
  the punch: `time_punches` has no UPDATE grant. Two take-backs at once: the one that deletes no row answers 404 and writes no audit entry.
- Not here: the screen (web slice of T-0255), automatic overtime per pattern (S2), several shifts or a location per weekday (S3).

## Requests on a removed shift (`roster_requests`, T-0262 slice 3, no migration)

A roster change that removes or replaces the published shift of a day (publish of a rest day or of another pattern, unpublish,
and the direct `/v1/time/shift-assignments` create and delete) ends the requests that WAIT on that employee and day, in the same
transaction: the approval request is cancelled by the module (`approvals::requests::cancel_by_module`, CANCEL history row with
the reason `shift_removed`), the overtime request or short absence becomes CANCELLED (audit `time.overtime_request.close` /
`time.short_absence.close`, reason SHIFT_REMOVED, the actor is who changed the roster), and the requester and the employee get
`REQUEST_CLOSED_SHIFT_REMOVED` (kind of request and day only). The request tables keep a reason only on WITHDRAWN rows, so the
reason of a closed one lives on the approval history, in the audit and in the notice.

An APPROVED one is never changed: publish, unpublish and the publish preview list it in `affected_requests` (PENDING = closed /
would be closed, APPROVED = left for HR; only employees the caller's `time.attendance.read` covers; `closed_requests` counts
all). The direct assignment routes have no list in their answer: theirs is in their audit entry.

"Removed or replaced" = the day had a work plan from the published schedule and now has another pattern or another plan. The
same pattern and plan again, and a day that had no work plan, are left alone. Not covered: an edit of a pattern's own times
(`patterns`, `shifts::update`), which applies from tomorrow.

## Punch places (`punch_location`, T-0242 slice 1, migration 0072)
- Fourth policy kind PUNCH_LOCATION in the same engine: `PunchLocationRules` {mode SCHEDULE / ANY_COMPANY_LOCATION / ANYWHERE /
  BLOCKED / LOCATION_GROUP, channels MOBILE / WEB, location_group_id}. The default row (and a company without rows) is BLOCKED and marked `is_default` (exactly one per company: marking another clears it; the default is neither
  unmarked nor deleted). Resolution: own policy › first covering by position › the default › built-in BLOCKED. A new
  location policy goes ABOVE a last policy that covers everybody (`manage::goes_above_last`): that one stays the rule for new hires.
  The same holds for a new policy of every kind that names people (org units, groups, employees): it applies to them when saved;
  a new overtime / excuse / correction policy for everybody goes to the bottom. The conflict preview places a draft by the same function.
- `overrides`: one row per employee in `time_punch_policy_overrides` beats the order (`pick`); a policy someone has as his own is not
  deleted (409 IN_USE); counts in the list count an override first.
- `groups`: `time_punch_location_groups` + items (side IN / OUT / BOTH); 409 IN_USE while a policy names it. Groups, overrides and
  policy writes of the kind share one advisory lock (`manage::lock_kind`).
- `decide` is the whole place rule, pure, table-tested; `places_for` reads the fences (`people::fences`, ACTIVE locations with a fence
  only). Distance: `geo::Haversine` in whole metres; inside = distance <= radius. Accuracy and mocked position are separate gates.
  SCHEDULE reads the work location on the employee's record until slice 2 adds the place of the published shift.
- Not here (slice 2+): the punch itself, `time.self_punch.*` settings, the kept position (`time_punch_positions` exists, nothing writes
  it yet), devices, retention.

## Attendance policies (`policies`, T-0237, migrations 0066 + 0111)
- Three kinds (OVERTIME, EXCUSE, PUNCH_CORRECTION), each an ordered list in `time_policies` (`rules` = the kind's JSON, checked by
  `policies::checked_overtime` / `check_excuse` / `check_punch_correction`), whom it covers in `time_policy_targets` (an org unit with
  its sub-units, an employee, or since 0111 an employee group). The first policy by `position` that covers him wins
  (`policies::winner`).
- Group targets: membership is never stored. `policies::load_kind_for(tx, kind, only, on)` reads the members of the named groups
  (`people::groups::resolve`) at the date `on`, for one employee on the hot paths. `on` = the work day of a request (overtime,
  correction, short absence), the last day of the pay month (`overtime_premiums`, and `payroll::overtime::outdated` per run), today
  by the module clock on the screens and for a punch. Only the group's date rules (service months, probation) move with `on`: the
  employee's record, the named people, the policies and their order are read as they stand now. Naming a group needs what reading it needs
  (`people::groups::require_personal_right`); a named group cannot be deleted (`manage::TimePolicyGroupUses` in the group-use registry,
  registered in both binaries; the FK of 0111 has no delete action).
- Conflicts: someone whom two policies of a kind NAME (not the one for everybody) is listed with the policy that wins
  (`policies::conflicts`, at most `MAX_CONFLICTS_LISTED` rows + the full count; `TimePolicyList.conflicts`). Nothing is refused: the order
  decides, the report only says so. `manage::conflicts_preview` (`POST /v1/time/policies/conflicts`) answers the same for a draft before
  it is saved. A reader without the personal-data right of a group that ANY policy of the kind names (saved ones included, also in
  the draft preview) gets `conflicts.hidden = true` and no people, `employee_count_hidden = true` with 0 on every policy of the kind
  (`manage::list_in`), and `EffectiveTimePolicies.hidden = true` with the three kinds null for anybody but himself (`manage::effective`).
- A kind without any row = `Resolved::Builtin` = the behaviour before policies. `manage::list` / `create` / `order` write that default as
  a real row at position 1 (`ensure_default`); the migration writes no tenant row.
- Overtime money: `hourly wage + (multiplier − 1) × hourly basic`; 1.5 is the legal minimum (Art. 107), refused below it by the service
  and by a CHECK of 0066. Payroll reads `policies::overtime_premiums` (premium = multiplier − 1) into `EmployeeMonth.overtime_premium_bp`
  and keeps it in `OvertimeBasis.premium_bp`; `payroll::overtime::outdated` compares it with the policy of today.
- Readers: overtime requests (limits over waiting + approved minutes of the day / week / month; conditions = only after the day),
  punch corrections (`corrections::check_policy`: window + monthly cap), payroll, and since slice 2 short absences (below).
  `time_off_enabled` is stored only (no balance yet); the validity is the company setting
  `time.overtime_time_off_valid_days`.
- Every change locks the kind (advisory lock), is audited (`time.policy.*`) and needs `time.shift.manage`; reading needs a company-wide
  `time.attendance.read`; `manage::effective` = the three policies of one employee (his own included).

## The monthly sheet (`sheet`, spec ux/15)
- Computed on every read; only the answers of people are stored. The sheet row is created by the first answer.
- A decision stores the facts it was based on (`days::Facts`). Facts differ → the decision no longer counts, the row is open again
  with `day_changed`, and a client that sends the old `facts_key` gets 409 `DAY_CHANGED`. Facts hold only what the row is about.
- Order of a write: permission → sheet row `FOR NO KEY UPDATE` → compute → check → store → audit, in one transaction.
  A confirmed sheet refuses every write (409 `SHEET_CONFIRMED`).
- One decision in a call answers with its own error. Several answer row by row with status 200; the good ones are kept.
- Reach: reading needs `time.attendance.read` beyond oneself; deciding `time.sheet.manage`; the manager's answer `time.sheet.review`.
  Nobody decides his own record (403 `OWN_RECORD`), except the account owner. Another company's ids give 404.
- Reasons and notes are under RLS and never in logs or in the audit log.
- Payroll reads the month through `sheet/pay.rs`: `pay_month` (days with the answers applied, by the sheet of each day's legal entity),
  `versions_in_force`, and for differences `added_differences` + `corrected_month`. No money here.
- Two exemptions (T-0284). `punch_exempt`: the day is not judged. `deduction_exempt`: it is judged as every day, overtime counts, and the day
  carries the mark into the sheet, the confirmed sheet and payroll, where nothing is deducted for it. One day never has both (400
  `EXEMPTION_TWICE`). On an open sheet its absence and its missing punch ask nobody. An hours-per-week pattern is not judged in a week of
  which only some days are exempt. A change marks the calculated runs of its days (`PayrollLocks::attendance_changed`);
  with an hours-per-week pattern its days go on to the end of the week, where the minutes of the week stand.
- Writers of one employee's rules wait for each other (`rules::lock_rules`). Nobody gives himself one of the two exemptions, changes or ends it
  (403 `OWN_RECORD`), except the account owner. A change that leaves `deduction_exempt` out keeps what the rule has.
- `rules::create_many` and `rules::end_many` answer employee by employee; the good ones are kept, each is audited.
- An hours-per-week pattern is not judged in a week with a leave, a holiday, an exempt day or a day outside his service (b415-2): its hours
  are those of a whole week, and short hours can cost money now.

### Confirm and reopen (`sheet/confirm.rs`)
- One transaction: legal entity lock → sheet row → compute → checks → version → all days → pointer → event → notices → audit.
  The sheet's `facts_key` covers every day value and every answer; another value gives 409 `SHEET_CHANGED`.
- The confirmer must reach everyone of the sheet (403 `OUT_OF_REACH`); others read `facts_key` null.
- A confirmed sheet is shown from the stored days, never computed again.
- **Pay groups** (`sheet/switches.rs`, T-0280 S3i, migration 0140): the policy of a person is `Records::policy`, the company's with what his pay group states over it
  (`PayrollLocks::sheet_switches`). `insert_version` keeps it in `time_sheet_versions.switches`; NULL = confirmed before 0140, judged by the company's policy alone. Never read `scope.policy` for
  what is taken from one person.
- Reopening: refused from the pay run state SENT on, and when a difference of the month was settled. The run row is held through
  `PayrollLocks::run_state` (`NOWAIT`; 409 `PAYROLL_BUSY`). Waiting differences become VOID: their days count in the sheet again.

### The daily issues board and ready days (`sheet/board.rs`, `ready.rs`, T-0256 S1)
- **One store, two views.** An issue is a row of the sheet (`read::lines_of`) of kind ABSENCE (not one a waiting leave covers),
  LATE / EARLY_LEAVE / SHORT_HOURS (the POLICY row: one issue per day, of the first kind with minutes) or MISSING_PUNCH. APPLY,
  WAIVE and UNDO write or end a `time_sheet_decisions` row with `write::{check_decision, store, end_decision}` and the same audit
  actions as the sheet. Never add a board-only table for answers.
- States: OPEN (sheet row open), APPLIED (an absence CONFIRMED, or minutes policy deducts), WAIVED (EXCUSED, WAIVED, KEPT).
  Every issue carries the `actions` the caller may take now (none on a confirmed sheet or on his own day).
- Ready days (`time_sheet_ready_days`, 0084): marked per day by `time.sheet.manage` covering everybody; a day with open rows is
  skipped. READY = marked and no open row, computed on read, so a row that opens again unreadies the day without a write.

### Differences (`sheet/reconcile.rs`, `differences.rs`, `month_end.rs`)
- **Every writer of a fact calls `sheet::fact_changed` (or `holiday_changed`) in its own transaction**: punches, corrections, leave,
  holidays, short absences, overtime requests. It compares the day with what was settled last and keeps ONE waiting row per person and day, or none.
- **Every writer of a schedule calls `reconcile::refuse_confirmed_days` first** (409 `SHEET_CONFIRMED`).
- **One day of a person belongs to one sheet**: the one of the legal entity that employed him on that day. It comes from the TRANSFER events
  of the employment history (`people::entities`): the first move after the day tells whom he left, and without one it is his present entity.
  A move counts from the day it is entered and only finished days are confirmed, so the owner of a confirmed day never changes. Somebody who
  moved inside the month is on both sheets, each with its own days; for the reach of the caller he counts as one of the sheet's legal entity.
  Behind it: trigger `time_sheets_one_sheet_a_day` (0042).
- A changed hire date or end of service is a fact too, cause `EMPLOYMENT`: `people::employees::update` / `deactivate` call the port
  `people::service_dates::ServiceDates`, implemented by `sheet::SheetDates`. Like a late punch it makes a difference only where the effect
  changes: an absence outside his service is given back, an absence inside it counts. A present day stays silent; payroll counts the days of
  service itself. NOT covered: somebody who is created late with a hire date inside a confirmed month.
- `fact_changed` holds the employee rows, so a fact and a change of those dates are judged one after the other.
- Another time zone of a person's days reaches the same port (cause `EMPLOYMENT`, q709-3): his location's zone changes = ALL his days
  (`people::service_dates::every_day`); he moves to a location of another zone = his days from the effective date only
  (`days_from`, q722-2), so months before the move are not judged again. Until b709-3 / d709-2 are decided, an open month before a
  move is still read in the zone of today.

## Time zones (`zones`, T-0249 S2 + hardening of #709)
- One helper, `LocationZones`, answers every "which day is it for him": `offset` (the day's offset, read at local noon), `local_date` (his
  date at an instant), `midnight`, `day` (the plan read in his zone + its punch window), `on_work_date`, `last_over`. A location without a
  zone, a person without a location and a stored zone `jiff` does not know (warning in the log, d709-1) are Saudi time: exactly as before.
- Days of a zoned person stop at the day before HIS local today when `report::compute` (and an open sheet) reads them (q709-2): west of
  Saudi Arabia the Saudi "yesterday" is still running for some hours. Confirming a sheet judges every day up to the closing day.
- Validation that runs before the person is known (corrections, short absences) only refuses an instant that is on the work date in no
  zone (`may_be_on_work_date`); the exact check in his zone follows once he is read.
- People left out get their days as differences with nothing before. The days after an early closing day, and the week that ends in
  them, are judged once per version: by the daily job `sheet::run_month_end`, or when a later month is confirmed. The job has one transaction per legal entity.
- Nobody settles his own difference. `ADDED` goes to the month HR chose among `open_months`, else to the first open later sheet of the same legal entity (T-0231). The employee is told by
  payroll when that pay run is locked. Right and reach are checked before the lock of the legal entity and again under it.
- `move_difference` (T-0231 slice 2, migration 0065): an `ADDED` one goes to another of its `open_months`, or is `SETTLED_OUTSIDE` with a
  reason. The decision stays (`decided_at` orders the pricing); `expected_month` = the month the person saw (409 `STALE_VERSION`). Payroll
  answers through `PayrollLocks::difference_holder` whether a payslip holds it (409 `IN_RUN`, `ALREADY_PAID`) and holds every run of the
  legal entity from the earlier month on that is not locked. The database allows these two changes of an ADDED row and nothing else.
- One that a sent settlement has (`PayrollLocks::in_settlement`, T-0290) is neither decided nor moved, and its sheet is not reopened: 409
  IN_SETTLEMENT. The confirmed settlement writes the decision (`sheet::settle_in_settlement`): SETTLED_OUTSIDE, or IGNORED when HR left it out.
- `difference` reads one by id with the reach of the list: 404 for an unknown id and for one out of reach.
- Not a difference by themselves: a changed org unit or Ramadan date.
- `reports::month_sheet` makes the PDF and the Excel file from `sheet::export_data`.

## Ports
`AbsenceCalendar` (holidays, approved and waiting leave; implemented by `leave`) and `PayrollLocks` (implemented by `payroll`).
Holidays (T-0254 S4): `holidays_of(tx, employees, from, to)` → `HolidayDates` (`on(employee, date)`) = the company's and each person's
own (work location, area, org unit); the judged days, the live board, short absences, overtime requests and payroll's sheet read it.
`holidays(tx, from, to)` = the company's only (the roster and its checks, the demo; to move to `holidays_of` after T-0262 S1).
`sheet::holiday_changed(calendar, tx, from, to)` takes the days of a range.
`AbsenceCalendar::leave_mask` (T-0247) is the reader's view of the leave types: a private type shows as `private` to a reader outside
the employee and the holders of `leave.paper.open` with her in scope. It is applied at the read edge only (roster and its export,
`report::employee_days`, the sheet rows, its files and its differences); `LeaveSpan`, `PendingLeave`, `time_sheet_days` and what payroll
reads keep the real code. A difference's `facts_key` given to a reader outside the circle names `private`; the decision accepts it.
It implements `people::service_dates::ServiceDates` (`sheet::SheetDates`, wired in the api).

Tests: `cargo test -p attendance` (unit, and `tests/*_db.rs` on a real PostgreSQL).

## Punch reminders (T-0265)
`src/punch_reminders.rs`: four reminders around the shift to the employee who checks in himself (settings
`time.punch_reminder.*`, minutes, 0 = off), sent by the per-minute job `time.punch_reminders.send` as the in-app
notification PUNCH_REMINDER. It reads the shift book and the day plan; it must not change the day computation.
On a day with a flexible start (T-0255): "before start" stays at the earliest start; "before late" counts the grace
from the latest allowed start; "before end" and "after end" come at the end the person owes, which is the shift end
moved by `DayPlan::end_moved_by` (the minutes the judged day itself uses: his check-in as the day reads it, never the
minutes of an approved short absence). The job looks for an end reminder from its earliest moment up to the flexible
minutes later, and only then reads the person's punches, accepted punches and approved absences (batched, never per
person); nothing is sent at the plain end to a person whose end moved. Whether he "is in" is still read from the raw
punches of the day's window, not from the judged day.

## The sheet of a pay group (`sheet::places`, T-0288 S2, migration 0163)
- A sheet is `SheetOf { entity, group }` and a month. Without `group` it is the sheet of the legal entity, as before. A pay group that counts other days than the calendar month has its own: the people it pays, each with his days.
- **Who stands where is asked of payroll** (`PayrollLocks::sheet_places`) while a sheet is open; there is no second rule here. A confirmed version keeps it (`time_sheet_people`, `counted_from`), so a confirmed day never changes its sheet.
- Every day of a person is on exactly one sheet: a day confirmed elsewhere is left out of an open one, and the database refuses a second confirmation of it (`time_sheets_one_sheet_a_day`).
- **A whole sheet left out** (S2c, 0168, `left_out` of a confirmation): a version without effect, also when people punched. Nobody on it gets a difference later, his payslip says ATTENDANCE_LEFT_OUT and no day until which attendance was counted. `left_out_punches` says how many people and days with punches pay does not take: the run shows it and the approver reads it in the request (`attendance_left_out_people`, `attendance_left_out_days`). Differences of earlier months that were added to this sheet are still paid.
- **A run sent before its sheet was confirmed** (S2d, 0172, `sheet/unpaid.rs`): payroll pays the people on it without attendance (`payroll::unconfirmed`). When the sheet takes force each of them is written in `time_sheet_unpaid_people`: the version keeps his days as HR confirmed them, pay never counts them in their own month, and every day that would have changed it opens a difference `PAID_BEFORE` against what the run paid: the full day, or the leave it counted (`AbsenceCalendar::leave_in_force` at the lock). A leave the run did not know is such a difference too. Such a sheet can be opened again although the run was sent, as long as none of these differences is settled.
- **The named reviewer of a group** (S2b, 0168) is asked of payroll too (`PayrollLocks::reviewed_by`). `Reach::on(sheet)` is the only place that gives him everybody on that sheet; every read and write of a sheet or a difference goes through it. He decides the days of the sheet; correcting a punch needs its own permission as before (q1104-2). Another sheet, the one of the legal entity included, stays closed to him, and nobody decides his own days.
- The sheet of a group can be confirmed from the day after its last day; the closing day of the company is not for it. A corrected day goes into the next open sheet of the group that pays him.
