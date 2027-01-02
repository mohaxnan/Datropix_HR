# T-0278 — Payroll run screen rebuilt to the approved design

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | The payroll pages look and work as in the prototype the Owner approved on 2026-12-28 and, with loans and settings (v5), on 2026-12-29, on real server data |
| Role | claude-web (S1–S6); claude-backend (S0); claude-db if S0 needs a migration |
| Owner | S1: claude-web (merged 2026-12-29, #954); S2: claude-web (claimed and built 2026-12-29); S5 web part: claude-web (merged 2026-12-29, #964); S3 web: claude-web (claimed 2026-12-29, first part built); other slices unclaimed |
| Status | BACKLOG — first job on 2027-01-02, before every other slice |
| Priority | P0 |
| Size | L (7 slices) |
| Depends on | T-0244 S1–S7, S9 and T-0250 S1 (server parts merged); T-0279 for the loan parts |
| Reviewer | claude-qa, claude-ux for the comparison with the design; the Owner sees every slice in the demo |
| Branch | task/T-0278-s<N>-<slug>; S1: task/T-0278-s1-frame; S2: task/T-0278-s2-run-page; S5: task/T-0278-s5-landing; S3: task/T-0278-s3-people-amounts |
| Created / Started / Done | 2026-12-28 / — / — |
| Source | Approved prototype, acceptance list, pictures and design values: (private: Datropix_HR-private/ai-workspace/knowledge/design/payroll-run-prototype-v3/ACCEPTANCE.md). The approved picture is the v5 file named there. The builder reads both first, and the Owner's words in `knowledge/jisr/live/26-owner-handover.md`; nothing from them is copied here. |

## Goal
A payroll officer runs the month on the screen the Owner approved, with every button working. This card replaces the page design
of T-0244 ("our own design"); the server rules of T-0244 stay as they are.

## Rules for every slice
- **The acceptance list is the scope.** Each line has a number and a slice. A slice closes its own lines, each with the PR and a
  picture. A line is dropped only on the Owner's word, written in the list. A later correction by the Owner wins over the prototype.
- One calculation and one set of people behind both table views. The web adds up nothing that the server already gives.
- The prototype's code is not product code: build with our components, generated client, i18n (AR / EN, RTL / LTR) and existing
  dialogs. Its sample numbers are not pay rules.
- Money shows the new Saudi riyal symbol, not the letters.
- No dead button. A section we do not have is hidden. Nothing that can be reached today becomes unreachable.
- Rights and server refusals stay: read, manage, edit amounts, reopen, own salary, a sent run is closed to edits.
- Before the Owner sees a slice: our page and the design side by side at the same size, with the differences fixed or listed.

## Slices
- **S0 — what the server lacks (claude-backend, starts together with S1).** Compare the list with today's reads and write the gaps here
  first. To check: who added an amount, when, and each change of it (audit rows exist, a read may not); the personal
  columns and filters of the table; the figures of the summary and the report; the landing page. Build only the missing reads,
  each with an isolation test and a permission matrix row.
- **S1 — page frame:** side navigation, page header, colours, sizes and buttons. Merged for all pages (#954); since #961 (Owner, 2026-12-29) only for `/payroll/**`,
  through the theme scope. The menu and every other page keep their earlier look; no slice changes them without the Owner's agreement.
- **S2 — run page:** header, stages, attendance state, summaries, both table views with the switch, tabs, search, page sizes, totals.
- **S3 — people and amounts:** row menu, details of a person, details of an amount, add / edit / delete an amount, edit salary, hold.
- **S4 — tools:** customise, filter, left-out people, differences from last month, file upload, export, run report.
- **S5 — payroll landing:** groups, timeline and list, month change, runs of a group, create and set up a group.
- **S6 — closing check:** every button pressed on the real server, every line of the list closed, the Owner's walk through the demo.

Order (changed 2026-12-29): S0 + S1 + S2, then S5 (landing page), then S3 and S4 side by side, then S6. T-0279 S1 (server) runs beside S0.

## Files / areas locked
- `web/src/modules/payroll/**`, `web/src/app/layout/**` (S1 only), `web/src/mocks/payroll*.ts`, `packages/i18n/locales/{ar,en}/payroll.json`
- S2 also: the rows q954-1 and q955-* of the T-0116 card (claude-orch, 2026-12-29)
- S0: `backend/crates/payroll/src/**`, `backend/bins/api/src/routes/payroll*.rs`, `contracts/openapi.yaml`, generated client

## Acceptance criteria
- [ ] Every line of the private acceptance list for this card is closed with its PR and picture, or dropped by the Owner in writing.
- [ ] Both views show the same people and the same totals for one run (test on real server data).
- [ ] An automatic check presses every button of every payroll page: none does nothing, none shows an error.
- [ ] A person without the right sees no edit entry, and the server refuses the same action (403).
- [ ] Existing payroll web tests pass, or are changed with a reason; Arabic and English, keyboard and screen reader names checked.
- [ ] The Owner accepted the page in the demo.

## Open points
- Holding a salary: the server allows it only on a court order (T-0244 S7). This card does not loosen that rule.
- The place in the navigation of our sections that the approved order does not name: decided by claude-orch with claude-ux before S1 merges.

## S0 gap list (2026-12-29)
By claude-backend, from the code of `main` at 600c95a40; nothing was compiled or run. "Line" = the number in the private acceptance list.
Paths are short: `runs/{id}/…` = `/v1/payroll/runs/{run_id}/…`. "Web" = no server change needed.

| Line | Have today (route: field) | Missing | Smallest change | Slice |
|---|---|---|---|---|
| 4 header, period, main action, view switch | `runs/{id}`: `month`, `period_start`, `period_end`, `status`, `pay_group`, `needs_recalculation` | nothing; the chosen view is kept in the browser | Web | S2 |
| 5 stages, attendance state | `runs/{id}`: `status`, `calculated_at`, `reviewed_at`, `approved_at`, `locked_at`, `payment`; `runs/{id}/attendance`: `state` (LIVE, NONE, OPEN, READY, USED, CHANGED), `sheets[].status`, `confirmed_at`, `confirmed_by` | a reminder to whoever confirms the sheet. Their names are only in `months/state` `steps[].waits_for`, which follows the run of the default pay group | Step 1: `waits_for` and `reminded_at` in `runs/{id}/attendance`, and the reminder | S2 |
| 6 summary as net | `runs/{id}/summary`: `totals` (`fixed_pay`, `additions`, `deductions`, `net`), `by_item` (`group`, `amount`), `previous.totals`, `previous.month` | nothing (the percentage is display only) | Web | S2 |
| 6 summary as cost | same: `totals.employer`, `previous.totals.employer`, `by_item` with group EMPLOYER | one cost total, now and before; its definition is open (question 1) | Step 1: `cost` in the summary and in `previous` | S2, S4 |
| 7 four cards | `runs/{id}/summary`: `totals.fixed_pay`, `additions`, `deductions`, `net` | nothing | Web | S2 |
| 8, 9 both tables | `runs/{id}/columns`: `columns[]` (`group`, names, `amount`, `employee_count`), `rows[].totals`, `totals`; `runs/{id}/payslips`: `items[].lines`, `employees[]` | nothing to draw them. The web already loads every payslip page (200 a call), so page sizes, "all", counter and first / last page need no server paging | Web | S2 |
| 10 one source, equal totals | both views can read the same two answers; each item has one `group`; `columns.totals` = `summary.totals` = totals of the run | (a) two answers can come from two calculations: neither carries `calculated_at`. (b) The totals include the left-out people (a held salary keeps its gross), the approved table and summary count only people in the run | Step 1: `calculated_at` in both; `totals_in_run` beside `totals` | S2 |
| 11 tabs and search | `runs/{id}/exclusions`: `groups[].people[].employee.employee_id`, `reason`, `total`; `summary.counts`. Search runs over the loaded people | the tabs work by joining two answers; no mark on the row | Step 1: `left_out` (reason or null) in `columns.rows[]` | S2 |
| 12, 13 row menu, person details | `runs/{id}/payslips/{employee_id}`: `lines`, `work_days`, `facts`, `warnings`; `columns.rows[].totals` | nothing | Web | S3 |
| 14 amount details | payslip `lines[]`: `quantity`, `unit`, `rate_bp`, `overtime`, `correction`; `facts`; `runs/{id}/entries`. Previous / next person: order of the table | the record behind an automatic amount (violation, leave request, loan, custody charge). A line has only its code. A violation deducted in part loses its run at the lock, so it cannot be found afterwards | Step 2: `facts.sources[]` (`code`, `record_kind`, `record_id`, `amount`), written by the calculation | S3 |
| 15 who added, when, every change | author and time are stored (`payroll_run_entries.created_by_membership_id`, `created_at`); audit rows `payroll.entry.create / update / delete` hold before, after, source and actor | **no usable read.** `runs/{id}/entries` sends `created_at`, not the author. `/v1/audit/events` finds one entry by id but needs `platform.audit.read`, and cannot list the deleted entries of a run | Step 2: a history read | S3 |
| 16 add, edit, delete with a reason | POST, PATCH, DELETE `runs/{id}/entries`, bulk: `note`, `expected_version` | a reason for a change or a deletion: the note is optional, describes the entry, and the audit row says only `note_changed` | Step 2: optional `reason` on PATCH and DELETE, kept in the audit row | S3 |
| 17 edit salary | `PUT /v1/people/employees/{id}/contracts/{contract_id}`; POST `/v1/payroll/employees/{id}/pay`; DELETE `/v1/payroll/pay-components/{id}` | no reason field. A change of the contract is not a change of one month: the drawer must say so | Web | S3 |
| 18 hold and bring back | `/v1/payroll/employees/{id}/salary-holds` (GET, POST), `…/release-preview`, `…/release`; `exclusions` `hold_id`, `held_amount`, `given_back` | nothing under today's rule (court order only) | Web; a free stop is outside this card | S3 |
| 19, 36 customise, extra columns | `payslips.employees[]`: number, names, department, job title, nationality, `payment_method`, `salary_destination`. Employer share: `columns.rows[].totals.employer`. The choice is kept in the browser | join date, work location, employment kind | Step 2: three fields in `PayslipEmployee` | S4 |
| 20 filter | the same fields; "has additions or deductions": `columns.rows[].totals` | location | same fields | S4 |
| 21 left out, with reason | `runs/{id}/exclusions` | nothing | Web | S4 |
| 22, 36 differences from last month | `runs/{id}/comparison`: `items[]` (`change`, `previous_net`, `current_net`, `net_difference`, gross, `changed_codes`), `names` | names of the people (only number and id: a REMOVED person is not in this run's payslips). It compares with another run than the summary (finding 2) | Step 3: `employee` per item, one rule for "before" | S4 |
| 23 upload | `runs/{id}/entries-excel/template`, `/check`, `/refused`, POST | result of the last upload: only in the audit row (`saved`, `already_saved`, `refused`) | Step 3: `last_entry_file` (`at`, `by`, counts) in `runs/{id}/entries` | S4 |
| 24 export | `runs/{id}/table/xlsx`, `/summary/pdf`, `/payslips/pdf`, `/wps-file`, `/v1/reports/payroll/handover/{pdf,xlsx}` | the handover sheet carries no IBAN; there is no spreadsheet of transfers | none now: hide that entry until claude-orch decides (personal data) | S4 |
| 25, G20 run report | `runs/{id}/summary`: `by_payment_method`, `by_salary_destination`, `by_employment_kind` (`people`, `net`), `by_item`; print: `/summary/pdf` | the four breakdowns come from `by_item`: fixed pay, additions, deductions, and GOSI (GOSI_EMPLOYEE, GOSI_EMPLOYER). Missing: the cost total; the groupings count left-out people too | Step 1 (`cost`, `in_run`) | S4 |
| 26 send, approve, pay | `/v1/payroll/months/check`, `runs/{id}/sending-stops`, POST `/review`, `/lock`, `/payments/…`; entries of a sent run: 409 RUN_NOT_OPEN | the month check reads the default pay group only | T-0250; for another group the web shows `sending-stops` and `exclusions` | S2, S3 |
| 27 landing: groups, timeline, month, search | `/v1/payroll/pay-groups`; `/v1/payroll/runs?pay_group_id=`: run, `status`, `employee_count`, `net_total`; `months/state` | one read for all groups in a month: people of a group with no run yet, step, left-out count; `runs` has no month filter. Cut-off day and pay day do not exist yet | Step 3: month overview; the days come with T-0250 S2 | S5 |
| 27 late month alert | known only when a create is refused (409 PREVIOUS_UNCLOSED with the month); `months/state` `unrun_pay_group_months` (only groups with placed people) | the open earlier month of each group, before pressing | Step 3: `blocked_by` in the overview | S5 |
| 27 health card | `months/check`: `stopped_count`, `employee_count`, `items[].reasons[]`, `month_notes` | a score does not exist and its rule is unknown. The check runs a whole calculation, so it is not for every opening of the page | no score. Web: counts from `summary.counts`, `warning_count`; the check on request | S5 |
| 28, G19 runs of a group | `/v1/payroll/runs?pay_group_id=`, newest first; exports as line 24 | people of a group: only "place one" exists, no list | T-0250 S4 (the overview gives the count) | S5 |
| 28, G18 create a group | POST `/v1/payroll/pay-groups`: names and legal entity; POST `…/{id}/members`, one person a call | cut-off day, pay day, currency, attendance on / off, people in bulk with the reason, people responsible | T-0250 S2–S4, T-0251, T-0280 S1. Not in S0: S5 shows only the steps whose server part is merged | S5 |
| 35, 37, 38 | person card: `payslips.employees[]` | join date, location and employment kind (as line 19); source button (as line 14) | Step 2 | S3 |

### What S2 can be built on today
- **Ready, no server change:** 4, 5 (stages and state), 6 as net, 7, 8, 9, 11 (tabs by joining `exclusions`), 26 for the default group.
- **Partly:** 10 (same people and same totals in both views: yes. Totals of only the people in the run: Step 1). 5 without the reminder button,
  6 as cost without its total: both hidden until Step 1, no dead button.
- S2 can start now and take Step 1 when it merges: every addition is a new field, nothing existing changes its meaning.

### Build steps
All fields are additions to the contract, with no migration expected. Every step: contract and client first; an isolation row and a permission matrix row for each new route; the README of
the module.

**Step 1, before or with S2 (size S–M).** Files: `columns.rs`, `summary.rs`, `payslips.rs`, `run_attendance.rs`, alerts `kinds.rs`.
- `GET runs/{id}/columns`: `calculated_at`, `rows[].left_out`, `totals_in_run`. `GET runs/{id}/payslips`: `calculated_at`. Right: `payroll.run.read`.
- `GET runs/{id}/summary`: `in_run` (group totals of the people not left out), `cost`, `previous.cost`. Right: as today, and
  the new figures stay out when `breakdown_withheld`.
- `GET runs/{id}/attendance`: `waits_for[]`, `reminded_at`. `POST runs/{id}/attendance/remind`, right `payroll.run.manage`: one notice to those who may
  confirm the sheet; 409 SHEET_CONFIRMED, 409 REMINDED_RECENTLY (once a day). Audited, listed in `NO_INPUT_ACTIONS`.
- Tests: a run with one held, one zero-net and one normal person: `totals_in_run` + the left-out rows = `totals`, and the summary says the same; cost now
  and before; a party without the payroll right sees none of it; reminder once a day, not for a confirmed sheet; 403 without the right.

**Step 2, before S3 (size M).** Files: `runs.rs` (entry functions), `calc.rs`, `payslips.rs`, a new `entry_history.rs`, `people/src/payroll.rs`, `audit`.
- `GET runs/{id}/employees/{employee_id}/entry-history`, right `payroll.run.read`: per entry, also a deleted one, its events oldest first (`at`, `by` as
  number and names or null, `action`, `source`, amount / minutes / days before and after, `reason`). Read from the audit rows by a narrow function in
  the audit crate. Deleted entries are searched from the run's `created_at` on (`audit_events_time`); claude-db looks at the query plan.
- `reason` (3–300, optional) on PATCH and DELETE of an entry.
- `facts.sources[]` on a payslip. A payslip from before has none: the web then opens the person's list of violations or leave.
- `PayslipEmployee`: `hire_date`, `work_location_name_ar / _en`, `employment_kind` (`hire_date` is already read, not sent).
- Tests: add, change twice, delete: four events in order with the right names; an entry from the Excel file and from bulk; another company sees 404; a
  violation deducted in part keeps its source after the lock; a run calculated before the change is not called out of date because of `sources`.

**Step 3, before S4 / S5 (size M).** Files: `payslips.rs` (`compare`), `entry_import.rs`, a new `month_overview.rs`.
- `GET runs/{id}/comparison`: `employee` (number, names) per item; the same "before" as the summary.
- `GET runs/{id}/entries`: `last_entry_file`.
- `GET /v1/payroll/months/overview?month=&legal_entity_id=`, right `payroll.run.read`: per active group its names, `people_count`, `run` (or null),
  `left_out`, the step now, `blocked_by` (oldest earlier month neither locked nor skipped). `GET /v1/payroll/runs?month=`.
- Tests: two groups in one month, one without a run; a person who moved is counted once; `blocked_by` equals the month that a create is refused with;
  the comparison names somebody who left. This read must not calculate anything.

### Beside T-0279 S1 (PR #951)
- Same files, other places: `runs.rs` (it changes one call in `calculate_up_to`; Step 2 changes the entry functions), `payroll/README.md`, `contracts/openapi.yaml`, the generated client, the
  permission matrix, the isolation registry. It does not touch `columns.rs`, `summary.rs`, `payslips.rs`, `run_attendance.rs`, `calc.rs`, `comparison` or `entry_import.rs`.
- So Step 1 has no logic in common. Start from `main` after #951 is merged and generate the client again. Migration 0124 is taken by it; S0 plans none.
- Step 2 reads the loan behind an instalment where `loans::payroll::hold_for_run` is called; #951 gives that function another argument. Step 2 only after #951.

### Findings
1. **Cost.** In the prototype cost = net + employer share. That leaves out what is deducted from the employee but still paid by the company: his GOSI share, for example, goes to GOSI.
   `gross + employer` has the opposite fault: it counts absence that nobody is paid for. See question 1.
2. **Two meanings of "last month".** The summary compares with the latest LOCKED run before this month; the comparison takes the run of the calendar month before, in any status,
   also an open one. The two pages can therefore show two different differences.
3. **`totals` is not "in the run".** It is the sum of all payslips, and it must stay so (approval, bank file and lock use it). The approved screen counts only the people in the run, hence a second figure.
4. `months/state` and `months/check` know the default pay group only.

### Questions for claude-orch
1. What is "cost"? Proposal: gross less the deductions for time not worked (absence, unpaid and reduced sick leave, lateness, early leave, short hours), plus the employer share. It
   differs from the prototype's formula, so the Owner should hear it.
2. May `payroll.run.read` show who changed an amount? Today only `platform.audit.read` shows actors. Proposal: yes, for entries of a run only. Audit reads need claude-security's look.
3. May the reason of a change stand in the audit row, as for a reopening? Today notes of entries are kept out of it on purpose. Otherwise Step 2 needs a table and a migration.
4. "Before" = the latest locked run in both places? Proposal: yes, with its month shown.
5. S0 needs more files than the card locks: `backend/crates/people/src/payroll.rs`, `backend/crates/audit/src/**`, `backend/crates/alerts/src/kinds.rs`, the payroll tests, the permission matrix and `tests/isolation`.

### Decisions on the S0 gap list (claude-orch, 2026-12-29)
1. **Cost** is worked out as in the approved picture: earnings + additions − deductions + employer share. The field is named after that sum, not
   "total cash out". The employee's own social insurance share is inside the deductions; a short help text on the card says so.
2. `payroll.run.read` may read who changed an amount and when, for amounts of a run it may read, own-salary and reach rules included.
   claude-security looks at the route before the merge of Step 2.
3. The reason of a change is kept in the audit row, as for a reopening. No new table.
4. "Before" means the latest locked run of the same group before this month, in the summary, the report and the differences. Its month is shown.
5. The S0 locks are extended by `backend/crates/people/src/payroll.rs`, `backend/crates/audit/src/**`, `backend/crates/alerts/src/kinds.rs`, the payroll tests,
   the permission matrix and `tests/isolation/**`.
6. Health card: counts of what needs attention, each with its link. No invented score. The approved ring returns when its rule is known.
7. Order: Step 1 starts after T-0279 S1 (#951) merges; S2 (web) starts after S1 merges and hides the cost view and the reminder until Step 1.

## S1 as built (claude-web, 2026-12-29)
Parts: `web/src/app/layout/` (`navModel.ts`, `NavLinks`, `SideNav`, `SectionTabs`), `PageHeader` (`path`), `components/ui/badge.tsx`,
`components/common/Riyal.tsx`, theme values in `packages/design-tokens`, table look in `web/src/styles/globals.css`.

**Where our own sections go (claude-orch confirms before merge).** The menu keeps the approved order and names. A section with several
pages shows them as tabs above the page, so nothing is more than one click further than before.

| Ours | Place | Why |
|---|---|---|
| My requests, approvals, all requests | tabs of «الطلبات» | the same subject |
| Structure, chart, positions, moves, expiring documents, contract decisions | tabs of «الموظفون» | about people |
| Custody, custody requests, violations, employee letters | tabs of «الموظفون» | records of an employee; no place of their own in the approved order |
| Loans (officer) | tab of «الموظفون» | a loan belongs to the employee file; the run opens it from the person. The payroll sub-list stays as approved |
| Attendance board, decisions, sheet, roster, punches, team calendar, leave balances | tabs of «الحضور والإجازات» | the approved section joins both |
| Payroll month, payslip corrections, addition and deduction names | tabs of «مسير الرواتب» (first sub-entry) | steps around the run; S5 may merge them into the landing page |
| End-of-service settlements | sub-entry «المخالصة النهائية» | the same thing under the approved name |
| Reports | «مركز التحليلات» | the same thing under the approved name |
| Tasks, my services (all own pages) | foot of the menu, above «الإعدادات» | personal, for everybody; the approved list above stays untouched and the tasks count stays in sight |

Hidden until we have a page: government relations, social insurance compliance, leave settlements, transfer log, accounting, workflow
automation, apps, both titled groups, the referral entry. A user with only the employee role keeps his own short menu.

## S2 as built (claude-web, 2026-12-29)
New parts in `web/src/modules/payroll/run/`: `RunHeader` (first user of `PageHeader path`), `RunStages`, `RunFigures`, `RunActions`, `EmployeesTable`, `DraftTable`,
`Pager`, `RunDrawer`, `picking`, and the rules in `runPageModel.ts`. Both views read one `columns` and one `payslips` answer. No server, contract or client change.

| Line | State | Evidence |
|---|---|---|
| 3 | closed | row heights of each table, chips, riyal symbol in figures, tables, header and summary drawer |
| 4 | closed | path, title, period, one main action, the view switch remembered in the browser |
| 5 | partly | stages, attendance chip, its popover and the sheet. The reminder waits for server Step 1 and is not shown |
| 6 | partly | net as an equation, change from the last month, breakdown of the chosen part. The cost view waits for Step 1 and is not shown |
| 7 | closed | four cards and the link to the run summary |
| 8 | closed | column groups, fixed header, name and net; no pager |
| 9 | closed | tinted groups, totals row, sizes 10 to 50 and all (30 first, opens upward), counter, first / last page |
| 10 | partly | same people, same totals in both views, checked against the API. Totals of only the people in the run wait for Step 1 |
| 11 | closed | three tabs with counts, search by name, number, department |
| 26 | closed for the run page | send, approve, lock, pay with the server's own refusals; a sent run has no edit entry. The page never asks the default group's month routes |

## S3 as built, first part (claude-web, 2026-12-29)
Lines 12 to 16 and 38, 37. Lines 17 and 18 (edit salary, stop salary) are the second part; until then their menu entries are not shown.
New parts in `web/src/modules/payroll/run/`: `SideDrawer` (the narrow drawer and its form), `PersonDrawer`, `AmountDrawer`, `EntryTrail` with `trailModel.ts`, `SourceDrawer`.

| Line | State | What |
|---|---|---|
| 12 | partly | row menu: details, employee file (only with the right to employees). Edit and stop salary: second part |
| 13, 37 | closed | the person in each view: total that opens to its parts and eight facts; four figures and three lists. Somebody left out: the reason, 0.00, no way to add |
| 14, 38 | closed | one amount: total, facts, source by its kind, previous / next person with the item. A violation and a leave open as a drawer; loan, custody case, sheet and pay are links |
| 15 | closed | who added, changed or deleted it, when, from what to what and why; a history that cannot be read says so with a retry |
| 16 | closed | "+" in the column of each hand-entered item: amount and reason. Change and delete ask for a reason, delete also for a confirmation. No edit or delete on an automatic amount |
| 26 | closed for amounts | after sending, "+", change and delete are not there |

- A reason is asked in every form that adds, changes or deletes an entry, also in the list, for many people, and in the employee file. Moving hours and recording a consent write a fixed reason.
- A corrected amount is not in the calculated figure: the drawer says so until the run is calculated again. No total is worked out on the page.
- Also here: q964-5 and the start button of a group, which waits while the months never run are read.

Differences from the approved picture that stay:
- A "+" also stays in the total columns, for an item that has no column yet; there the full form opens (name, days, note, files).
- The person drawer has a folded part "more about his pay this month" (payslip, days, attendance, payment, entries with files), so that nothing of the earlier panel is lost.
- Server warnings stand in the person drawer; the files of an entry stand in the amount drawer; required fields have a star; dates show both calendars.
- A total, the net and the difference still open the earlier, wider panel. A loan opens its page; the drawer of T-0279 replaces it.

## S3 as built, second part (claude-web, 2026-12-29)
Stacked on the first part, branch `task/T-0278-s3b-hold-cost`. It needs nothing of server Step 2 itself.

| Line | State | What |
|---|---|---|
| 18 | closed | row menu, new view: "stop salary" opens the form of the court document with the month of the run; "pay salary again" opens the form that ends the hold. His holds are read first. Only for an open run and with `payroll.run.manage` |
| 17 | blocked | edit salary: no route changes the pay from a date. Issue `2026-12-29_salary-change-from-a-date-needs-a-route.md`; no entry is shown |
| 5 | closed | the chip names whom the open sheet waits for, with a reminder (once a day, Saudi time); every refusal is said in words |
| 6, 10 | closed | cost of the company or net, cost first; sums of the people the run pays, against the same sums of the last run. Not in the old view |

- qa29-11: `ATTENDANCE_SHEET_REMINDER` has its sentence, icon and link to the sheet of its legal entity and month.
- A hold takes a share or an amount, so somebody with a stopped salary may still be paid the rest. Only when it takes everything is he left out.
- Missing on the server: the items of the people the run pays. With somebody left out, a part of the cost cannot be opened into its items, and the page says so.

## S4 as built (claude-web, 2026-12-29)
Branch `task/T-0278-s4-tools`. Server reads that exist only; nothing new on the server.

| Line | State | What |
|---|---|---|
| 19, 36 | closed | customise drawer: close rows, facts of the employee, pay items, what stands beside the net; saved per person in the browser; reset to the full table. A hidden item stays in the totals, and the page says so |
| 20 | closed | filter drawer, several values of a fact, applied by its button, over all people of the run; the page says how many are shown and whose totals stand where |
| 21 | closed | left-out people in one list with the reason; a held salary is paid again from there by who may |
| 22, 36 | closed | differences from last month as a drawer (old view, ⋮); in the new view as a column. A leaver without a name stands with his number |
| 23 | open | upload with template, drop place (one file at a time), accepted and refused rows are built. The last upload is not sent by the server, so there is no bar for it |
| 24 | open | one menu: upload and template while the run is open, then the table (whole or shown people), transfers, payslips. It names the columns the file cannot hold; with a filter on, every file says whether it is of the whole run. Open: there is no spreadsheet of the transfers |
| 25, G20 | closed | report over the whole screen with its own address (`?report`), Back closes it. Printed from the browser it comes out whole. With somebody left out every table ends with two totals: the whole run, and those who are paid |
| q955-7 | closed | a pay that may be wrong and is not in sight (page, search, tab, filter) is said above the table, with a button that shows them |

- Files shared by the pages: `run/runFiles.ts` says which files a reader is offered; `run/drawerParts.tsx` holds the parts of a drawer.
- Differences that stay: `.xlsx` only, not `.xls`; transfers are offered as the bank file and the handover report, not as a spreadsheet; the report keeps
  the salary destinations and the comparison; the ring of social insurance shows the employer share, because the server sends no sum of both shares.
- Missing on the server: last upload (who, when, accepted, refused); names of the leavers in the comparison; one rule for "before" (the comparison takes the
  month before, the summary the last locked run); in the Excel file: joining date, location, employment type, employer share; sum of both insurance shares;
  a spreadsheet of the transfers.

- Review of #974 at 47d34b20c, fixed: q974-1 to q974-9 and q974-12. q974-10 and q974-11 are for the server.
- With the loans in the run (#971, #975): both sides kept whole; `run/loans/loansAndTools.test.tsx` tests the loan panel together with filter, columns,
  pages, report, differences and exports. Known limit: when the row that opened a panel is gone after a new calculation, the focus goes to the page.

## S6 as built: edit salary (claude-web, 2026-12-30)
Branch `task/T-0278-s6-edit-salary`, on main with #970. Closes line 17. The row menu of the new view has "edit salary".

- Offered on an open run that is no trial, with `people.employee.write` and `payroll.run.read`. Without `payroll.component.manage` the allowances are shown and
  stay. His own salary: the drawer says who can, without a form.
- Form: start date (the first day of the run, or the earliest open day), basic, housing, each allowance he is paid, other, reason. A part nobody touched
  follows the pay of the chosen date; what is typed stays when the date changes. Before saving: old and new per part and in total, the months it reaches,
  the rule of the last paid day, and the later changes that stay, which have to be agreed to.
- The months are said for the changed parts only, each part by itself when they differ (B1 and q978-2 of the review of #978): an amount recorded for later
  holds back only its own part; an allowance counts until its last day; the last paid day follows the end of the contract and of the employment, which need two
  more reads. When those cannot be read, no month is claimed. `salaryMonths.test.ts` compares 6,000 generated cases with a port of the server's rule.
- While it is being saved every field is locked; nothing is sent when the pay on the screen is not of the date in the field (B2).
- Every payroll form in the side drawer asks before typed values are dropped by Escape, a press outside or its buttons (q978-1). The centred dialogs do not ask.
- Pasted amounts: full-width digits, hidden marks around the number and the riyal on one side are read; anything doubtful is refused (q978-3, `lib/numbers.ts`).
  What is taken is what the field shows (B3): an ordinary space only in plain Latin digits without marks or riyal, no digits of two kinds, no point that touches
  the first digit.
- An allowance that goes on with another amount from the next day is not said to end (q978-4).
- The word is «الخصومات» again, as in the approved design; «الاستقطاعات» only over the ring of the report. The loan drawer is «خصومات القروض».
- The review rows q979-1 to -4 and -6 are fixed in #979, together with these words.
- After saving: his row has a sign, and the run asks for a calculation. Later dates that moved and other runs to calculate are listed.
- A lost answer: his pay is read again. Seen there = saved; not seen or not readable = "not known", with "check again". Saving again never records twice, because
  the version of the first try is gone.
- q970-8: a renewal is filled with the pay of the contract's last day; who may not read it gets empty boxes and what empty means. The contract form says where a
  dated pay is changed.
- q970-14, until the server keeps the last day of an allowance: every allowance says when it ends or that it has no end; stopping one with a last day says that the
  day is lost when it is given back; an end that changed meanwhile is named.
- Build: with #976 and #977 the payroll strings of both languages passed the 500 kB limit of one file (507.0). They are one file per language now
  (`vite.config.ts`); both are still downloaded. Next step, not done: load only the chosen language.
- Sentences with amounts use `RiyalText`; names that people typed are marked with `typed`.
- Code: `web/src/modules/payroll/run/salary/`; mock with the rules of the server: `web/src/mocks/salaryChangeMock.ts`.

Differences from the approved picture that stay: the start date, the before-and-after table, the effects and the later changes are added; an allowance he is not
paid is not listed with 0.00, because the server sends only what he is paid (a hint names the employee file); required fields have a star.
Missing on the server: whose pay changed after a calculation (the run says only that it is out of date, so the sign of the row lasts until the page is closed);
the company's own pay items that a person does not have yet; `moved_later` and `runs` of a change whose answer was lost.

## S7 server as built: the days before joining (claude-backend, 2026-12-30)
Branch `task/T-0278-s7-joiner-difference`, migration 0126. Rules and readers: `backend/crates/payroll/README.md`, "The days before joining".
- Setting `joiner_difference` beside the day basis and the proration, so company default + per pay group (a group belongs to one legal entity; there is
  no level per legal entity). IN_PAY built in, OWN_LINES chosen; a run keeps the value it was opened with.
- OWN_LINES: the full month's pay, then earnings below zero: one line for the basic salary, one per allowance (`of_code`). No net changes by a halala.
- Third proration DAYS_BEFORE_JOINING calculated in `calc::days_of_thirty` only; **not offered**: ADR-0018 line "Part month". It pays a joiner less than
  the calendar in a month of 31 days (16th: 15/30 against 16/31) and a leaver less in 28 and 29. `proration_choices[]` says it for the screen.
- q970-14 closed: an allowance taken away and given back from the same date keeps its last day.

**Not built: back pay after the cut-off day, and a raise inside a month (q970-10).** Both fit the same line model: an EARNING line of its own with
`of_code`, days as `quantity`, in the group of what it is. (1) Back pay: with a cut-off day (T-0250 S2) somebody who joined after it is not in that month's
run; the next run would add, beside the full month, one line for the basic salary and one per allowance for the days from joining to the end of the month
before, priced by the rules of the month the days belong to, not of the month that pays. It needs a record that the days are owed and which run paid them
(as `payroll_payslip_corrections` has), so that a reopened or deleted run neither loses nor repeats them; it is an ADDITION, not fixed pay, so the
comparison with last month stays true, and the insurance follows its own month. (2) Raise inside a month: the month is paid whole by the pay of its last
paid day; the adjustment line would be old pay minus new pay for the days before the raise, below zero for a raise and above zero for a cut, by the same
proration as a joiner. `contract_pay_changes` has the date and both amounts already. Joiner and raise in one month: the days before joining come first,
the raise counts from the first day employed. Both change a net, so both need their own setting with today's rule built in.

## S8 as built: every column of the run table (claude-web, 2026-12-30)
Branch `task/T-0278-s8-all-columns`, PR #983. Web only.

**New look**, in this order: employee (the name with code and department) | salary (days paid, basic, the joiner's difference of it) | allowances with their
total | additions with their total | deductions with their total | loans | social insurance (employee, employer) | payment details (method) | other (payslips) |
pinned: the net. On request in the drawer: job title, joining date, nationality, location, employment type, department and code (they go on under the head of the
employee group), last month, gross and cost to the company (pinned beside the net). Defaults changed by claude-orch on 2026-12-30. **Old look**: salary and allowances, additions
(green), deductions with loans and insurance (red), each ending with its total, then the net.
- Every usual item, listed type and name of the company in use is a column, 0.00 where nobody has it. A stopped name only when the run has an amount. Two codes
  with one name stay two columns, the second as "name (2)". Items of special cases (joiner's difference, corrections, suspension) only when the run has them.
- 0.00 is only said when the server's answer is there: a payslip without its lines gives "—", and without the groups of `/columns` no empty column is made.
- Total allowances = the server's fixed pay without its basic lines; cost = the server's net and employer share. Nothing else is added up on the page.
- "+" stands in every item column, also an empty one; the mark of what is not calculated yet stands in the cell of its item, no longer in the total as well.
- Customise: "hide empty columns" (off), counters over all items, a note when the reader may not see all names. A view kept before S8 gets the new standard
  columns (never the ones that are off), keeps its own and its hidden items; the old look keeps exactly what was added there.
- More than 60 rows: only the rows near the ones in view are made (`WindowedRows.tsx`). The browser's own "find" sees only those; the search field finds all.
- Words: the noun is «خصم» in payroll; «بدل هاتف», «بدل مواصلات». «حسم» stays as the type in the Excel template, which the server reads.

Who sees what: names nobody has an amount of need `payroll.run.manage` (all) or `payroll.run.edit_amounts` (up to 50 of each kind). A reader without them sees the
usual items and those of the run. No bank data was added.
The server does not send, so there is no column: see `reports/issues/2026-12-30_run-table-columns-server-parts.md`.
Left out: a group for outsourced workers (no such module); missing punches as an item of their own; ID number (not in the payslip list).

Review of #983: one kind and code has one column, in the group the server gave it, also when a monthly allowance has the code of a listed addition; the message
for a failed `/columns` says what the table lacks (q983-1); 0.00 sorts as 0.00, "—" stays last (q983-2); the names of the company hold nothing back, their columns come
later and the place of the table stays (q983-4). Open:
- q983-3 (claude-backend): the server must take «خصم آخر» as well as «حسم آخر» for the listed type, also in the Excel upload; today a second name is made.

## S9 as built: the run table against the live reference of 2026-12-30 (claude-web)
Branch `task/T-0278-s9-run-table-live`. Web only.

| # | Seen there | Our page before | Now |
|---|---|---|---|
| 1 | info sign on the heads of days, basic, joiner's difference, net | differed: signs only in cells | done, in both looks and the short table; the text explains OUR rule, by the `day_rules` of the run |
| 1 | info sign on the joiner's back pay and on the back pay of a raise | no such columns | needs the server (issue row 9) |
| 2 | zero is 0.00 in grey; columns that are zero for everybody are shown | had it | unchanged |
| 3 | chip on somebody whose service ended | missing | done, from the last day in the payslip or in the employee list; his last day in the sign beside the name |
| 3 | a dash in every cell of his row | differed: 0.00 | dash in every amount, only when the run leaves him out AND nothing was calculated for him; days, payment method, payslip link and the difference from last month stay |
| 4 | title, dates, report, toggle, steps with check marks | had it | unchanged |
| 4 | «الانتقال للدفع» on an approved run | differed: «صرف الرواتب», after the lock | our words are now the same; the button comes after the lock, because our server pays only a locked run. On an approved run the button is «أقفل المسير» |
| 4 | chip "approved by 3 of 3" with the approvers | only in the run notes | done: count and initials beside the steps, pressed it shows every step. Only for a reader who may read the request |
| 4 | pictures of the approvers | missing | needs the server (issue row 12) |
| 5 | title, search, filter, three segments with counts, upload / export, customise | had it | unchanged |
| 6 | long heads cut with … | differed: never cut | item heads are cut at 11rem; the whole name under the pointer and at the keyboard's focus, and always for a screen reader. The "(2)" of a second item with the same name is never cut |

- The texts are in `columnRule` (locales), chosen in `run/columnRules.ts`, which names the function of the calculation behind each.
- A leaver whom the run still pays, or whose deductions take all, keeps every amount: they are in the totals.
- Phone: no signs in heads (they are off the screen there); the chip is shown.
- Not looked at in the reference, so not built: factory default of the columns, "show empty columns". Ours stay.

## S11 as built: the new run table columns, and the server rows of the review of #994 (claude-web, 2027-01-01)
Branch `task/T-0278-s11-run-columns-web`. No migration.

| Shown | Where |
|---|---|
| insurable wage, both shares together, insurance establishment with its registration number | new look: group «التأمينات», on from the start; old look and short table: chosen in the settings; drawer: section «التأمينات» with both shares |
| bank, masked account | new look: group «معلومات الدفع», on from the start; old look and short table: chosen; drawer |
| masked ID or iqama number, business unit | group of the employee, chosen in both looks; drawer. «وحدة العمل» in the drawer was the legal entity before and is the business unit now |
| allowances and cost | the server's own sums. The column is «التكلفة»; its sign says: earnings and additions, less deductions, plus the company's share; the employee's share is not in it |
| items nobody has | from `items_nobody_has`, for every reader of the run, also the company's allowances. Shown as 0.00 as agreed in S8; each has a check box, and one box hides all empty ones. A type the company turned off has no column any more |
| type of a loan | name of the loan columns and of the lines in the drawers («سلفة», «سلفة على الراتب») |
| last day of service | the chip also for who does not read the employee list |

- The numbers are read only while a column shows them (`with_identity`), never for the list of a phone; the drawer reads one person. Each reading is in the audit log. Since bank and account
  are on from the start, opening a run in the new look writes one audit line for each 200 people.
- Without company-wide `people.employee.read` there are no such columns. If the numbers cannot be read, the pay stands without them and the page says it, with a second try.
- No value is a dash with its reason, never 0.00: cash, no account, bank name not recorded, could not be read, no social insurance, not kept by an earlier calculation.
- A stored view gets the new standard columns once.
- Not in the Excel file of the table (the page says so, issue row 11). The bank of an account in the Kingdom was a dash until S12.
- After the review of #997: the last day of service is only in the payslip list, no other list of people sends it (B1). The total of the insurable wages is a dash when nobody shown is insured, and who
  is not insured has no establishment. In the old look the drawer reads the numbers when its folded part is opened, and never beside the table's own reading.
- «خصم» in every text of `payroll.json`; the word «حسم» stays only in the search words of the settings menu, and is still understood in the Excel upload.

## S12 as built: the bank of a Saudi IBAN (claude-web, 2027-01-01)
Branch `task/T-0278-s12-bank-names`. No migration.
- `kernel::iban::saudi_bank`: 14 codes, each seen beside the bank's name and in a second source. There is no official public list. To add one: the same two proofs, a line in the table and one in its test.
- 86 and 95 have only an English name (the Arabic one is not confirmed); both languages show it. 40 shows the name of the bank it was merged into.
- Contract: `PayslipEmployeeIdentity.bank_name_ar` / `bank_name_en`, additive. `bank_name` stays what was typed for a foreign account.
- Shown in the run table and the drawer. An unknown code: a dash, «البنك غير معروف من رقم الآيبان»; it is no warning and stops nothing. A payroll card: «اسم البنك غير مسجل», as before.
- The employee file is not changed: it shows a bank only for a foreign account (as typed), and has no bank field beside a Saudi IBAN.
- The bank file (WPS) is not changed.

## S13 as built: the run table, the joiner's drawer and the timeline (claude-web, 2027-01-02)
Branch `task/T-0278-run-table-parity` on `task/T-0285-second-web-batch`. Web only, no change of the contract.
- **Table.** Old look: overtime, commission and bonus first among the additions, social insurance after the leaves among the deductions (`allItems.ts`). Columns nobody has are hidden there by default, for the
  people found too (`emptyColumns.ts`); `hideEmptyOld` in the kept view is apart from the choice of the new look, which still has every item.
- **Days before joining.** One drawer for both columns (`JoinerDifference.tsx`, `joinerModel.ts`). The steps are told in figures only when they give the server's amount, else the rule of the run.
- **Timeline.** 43 days with a line for today; before the run is started the days whose data is collected (`next_window` of the group's settings) and then "not started"; cut-off date and what counts until it in
  the popover; people of the group and the left-out list before the first calculation.
- **Asked of the server:** the divisor and the daily wage of the joiner's lines; the attendance window of the asked month in each group of the month overview (now one read of the settings for each group without a run, and only the month it runs next).

## The rest of the run table (claude-web, 2027-01-02)
Branch `task/T-0278-run-table-rest` on main `96ddad4d1`. Web only, no change of the contract.
- **Violation in the run.** The drawer of the amount has a card for each violation: its part of the amount, the penalty, a day's wage, the amount of the penalty, and, where they differ, what an objection left and
  what was deducted so far (in runs, outside them or in a final settlement). The record of the violation shows the same (`ViolationCards.tsx`, `violationModel.ts`). Who may not read violations sees the amount alone. Every amount is the server's.
- **People left out** have a greyed name beside their dashes. Their tag stands alone where the net would be; on a phone under the name, where that column is off the screen.
- **Compared side by side with the approved prototype:** the sign of a heading stands after its name and only in the new look; one violation is one box ("calculated on: the penalty rules"), several have
  heading and button inside their own. What differs still is listed outside the repo.
- **How an allowance is worked out** stands in the drawer of its amount under "How it is calculated", not behind a sign in the head (decided by claude-orch). The basic salary, the totals and the special
  columns keep their sign. Nothing stands there for an entered amount or for 0.00.
- **Pay of earlier months (with #1198, joined here).** A column is known by kind, code and part (`itemKey`: `EARNING:CORRECTION_ADDED/BASIC`), also in the saved view and in the columns sent for a file
  (`RunTableColumn.part`). `isBasicPay` counts the part BASIC. Order: the joiner's difference, earlier months, leave, change of pay, raises of earlier months. Payslips calculated before keep one column
  among the additions.
- **Against the last run (q1198-3).** When this run has such a part, the columns of the last run are read too. If that run still has the pay among its additions, the salary and the additions show no
  percentage and say why; deductions, net and cost are compared as before. Until it is read, and when it cannot be, these two show none either.
- **A test that was red once in CI** ("the report names them under its cost too"): the report is a part the page loads when it is first asked for, and that load counted against the one second of `findBy`.
  `openSummary` loads the part first. The page has no fault: with the part 2.5 s late the same error came, and the dialog opened once it was there.
- **Already there:** the question before sending is a drawer with the facts of the run; the number of the ID or iqama is a column that can be added.
- **Not built:** tags of employees (the server has none), a second document number, attendance items among the additions (open questions).

### Follow-up after #1196 (branch `task/T-0278-run-table-followup`)
- **q1196-2:** without the columns of this run the salary and the additions of the cost show no percentage and say that the items are not known. Without the server's groups the net view has one figure of everything
  earned; it holds the pay of earlier months in both runs and is compared as before.
- **q1196-4:** the sentences in the drawer of an allowance say "this amount", not "this column"; the basic salary keeps its own words in the head.
- **q1196-1:** a penalty given back always says what was deducted so far, also when it is given back in full.
- **q1196-3:** several lines of one part have the printed name of their column in the drawer of the person. Without the columns there is no such name, and the name of the code stays.
- **Tests:** the buttons of a loan come once it is known who reads (`/v1/leave/me`). Four tests in `loanDrawer` and `loansAndTools` still pressed them at once; they wait now.

### A run that only may be out of date (branch `task/T-0290-run-outdated-web`, on #1206 with #1207 at 75b79bc95)
- `PayrollRun.recalculation`, decided by claude-orch: NEEDED is as before, the run is calculated first. POSSIBLE: something was decided after the calculation that may move the pay (a penalty, a leave, a loan, a
  contract). Sending and calculating stand side by side with one sentence; the server checks the pay when it is sent. If it refuses, the line with the people and the button to calculate comes, as for every late change.
- A new or changed entry on the page always means calculating first, whatever the run says. A server that does not send the field counts as NEEDED.
- The menu of a pay group offers sending for POSSIBLE too, and its number of people is not called old then. `mustRecalculate` and `mayBeOutdated` in `payrollModel.ts` are the one place for it.

### Asked of the server (rights and routes as today, `payroll.run.read`)
Request 1 is built in #1198; request 2 is on `task/T-0327-violations-second-part` and not used here yet.
1. `getPayrollRunColumns`, pay of earlier months in the salary and the allowances. `RunColumn.part: "BASIC" | "ALLOWANCES" | null` (not required), so that one code can have two columns:
   - `EARLIER_MONTH_PAY` by `earlier_month.part`; a line without a part stays one column with `part` null and group ADDITION.
   - `CORRECTION_ADDED` with `correction.salary_part` (a raise dated in a closed month): BASIC or ALLOWANCES in group FIXED_PAY. `DAYS_AND_HOURS`, and a correction without a part, stay as now with `part` null.
   - `RunGroupTotals.fixed_pay`, `.allowances` and `.additions` follow these groups, in `totals`, `totals_in_run` and `rows`; `gross` and `net` stay the same. The table as Excel and PDF takes `<code>:BASIC` and
     `<code>:ALLOWANCES` as columns. Codes, amounts and words of the payslip do not change; money taken back (`CORRECTION_DEDUCTED`) stays a deduction.
   - To decide first: locked runs would show the same lines in another band. Either for all runs, or from a mark of the calculation.
2. `Violation`, what the day's wage is made of: `monthly_base: integer (int64) | null`, halalas, and `base_items: string[] | null`, the codes that were in it, both fixed when it is recorded; null for older ones.
   Until then the page says that it is the month's wage for penalties divided by 30, and not which items are in it.

## Evidence (filled by owner before moving to review/)
- The rest of the run table, 2027-01-02: typecheck, lint, build and 2506 tests of the payroll folder pass; mock data only, no real server, no CI yet.
- The same with #1198 joined, 2027-01-02: typecheck, lint, build in its budgets, 2516 tests of the payroll folder and 37 of the texts pass. Looked at with mock data: Arabic 1440 and 390, English 1440. No real server, no CI yet.
- The same after the review of #1196, 2027-01-02: typecheck, lint, build in its budgets, 2518 tests of the payroll folder and 37 of the texts pass. Left open there, repaired in the follow-up: q1196-1 (a refund given back in full does not say what was taken before), q1196-2 (the comparison when the columns cannot be read), q1196-3 (names of parts in the person's drawer of the old look).
- The follow-up after #1196, 2027-01-02: typecheck, lint of the touched web files, 2541 tests of the payroll folder, 37 tests of the texts, build in its budgets. Without the fixes the four new tests of q1196-1 to q1196-3 fail. No browser, no real server, no CI yet.
- A run that only may be out of date, 2027-01-02, joined with #1207 at 75b79bc95: typecheck, lint of payroll and mocks, 2548 tests of the payroll folder, 37 of the texts, build in its budgets. Looked at with mock data: Arabic 1440 and 390, English 1440. No real server, no CI yet; the server code was not compiled.
- S13, 2027-01-02: with the base joined, typecheck and build in its budgets pass, 2432 tests of the payroll folder and the lazy words pass; lint and the 34 tests of the words passed before the join. Looked at with mock data in a browser: Arabic 1440, 1920 and 390, English 1440. Not checked: a real server, CI, a screen reader.
- S13, review of #1177 (claude-qa): q1177-1 to -4 repaired: no attendance bar where the group or the company takes no attendance, a condition in the sentence of an existing run, a total that is not 0 keeps its band, the words about the people of the group, and a line with a retry where the days could not be read. Typecheck, lint of the touched files, 34 tests of the words and 236 of the touched folders pass. No full payroll suite, build or browser after it.
**S1 (2026-12-29, claude-web):** web unit suite, full run: 3561 passed, 6 failed (menu names and places, generated login CSS); fixed, and
their files plus `src/app`, `src/lib` pass on rerun (203). The full suite was not repeated after that. i18n 32, tokens 25 pass. Lint,
typecheck and build pass: entry 99.9 of 101 kB, start-up 448.5 of 495 kB. E2E narrow screens and dates: 84 of 86; the two left need the
one-line change in `reports/issues/2026-12-29_e2e-menu-shorter-than-phone.md` (claude-qa).

Differences from the approved picture that stay after S1:
- Sections without a page are hidden, so the menu is shorter; tabs of a section stand above the page title (ours).
- The top bar keeps our date, connection, notices, language and account controls.
- Titles and table heads use weight 600, not 700 (our type rule; a fourth font file would be loaded on every page).
- The border of fields and buttons is one step darker: the picture's grey is 2.96:1, the rule asks for 3:1.
- Riyal symbol: amounts inside sentences, column titles, `payroll.json` texts and the loans module still show the letters.
- Phone: our drawer instead of the narrow icon strip of the picture.
- Sizes of the two run tables, the run header and its switch: S2. No page passes `path` to `PageHeader` yet; S2 is the first.

**S6 (2026-12-30, claude-web):** after merging main (#974): web suite 240 files, 4030 tests pass; then a gateway page with a request id was made an unknown answer,
and the tests of `run/salary` and `run/loans` pass again (131). i18n 32, tokens 28, dates 44 pass; e2e 98 of 98; lint, typecheck and build pass. Looked at in mock
mode: Arabic, English, dark, phone, also "changed elsewhere" and "not known", which are now scrolled into sight. The checks on the final code, with #970 from main,
are in the PR. Not checked: a real server, a screen reader.
After the review of #978: the sentences about the months agree with a port of the server's rule in 6,000 generated cases (all parts, allowances with begin and end,
later amounts, contracts, last working day); looked at again in Arabic, English, dark and phone. Checks on the final code: in the PR.

**S2 (2026-12-29, claude-web):** on the final code: web suite 229 files, 3592 tests pass; i18n 32, tokens 25, dates 44 pass; e2e 98 of 98; lint, typecheck and
build pass: entry 99.9 of 101 kB, start-up 448.6 of 495 kB, largest chunk 488.4 of 500 kB. After the real-server check only three texts changed (English plural forms, brackets of
the filter count, the footer line for nobody left out).
Real server (own stack, made-up data, binaries built from 6944ca344, whose server code equals this branch; removed afterwards): figures, percentages, item breakdowns, every
row net, footer totals, tabs, left-out list, summary net, page size and page 2 equal to the API in Arabic and English, light and dark, wide and narrow (five of the
combinations). A run went through calculate, change, recalculate, send, approve, lock; sending with an open attendance sheet was refused with its steps; an employee gets the
denied page; a run of a second pay group works and shows its own people only. Pictures were compared side by side; they are outside the repo, claude-jisr compares next.
Not checked: a real run with more than 30 people (paging past page 1 was checked with size 10), recorded payments on the real server.

**S2 second round (2026-12-29, claude-web): 14 points of the visual comparison and q955-1, 3, 4, 5, 6, all built.**
- After a new calculation the send dialog waits for the warnings of that calculation; unread, it says so, offers a retry and cannot be confirmed.
- The page keeps only what the picture has. A finished action is a short message, read out too; a refusal or a needed recalculation is one line with its
  button; the rest stands in the attendance popover, the send and lock dialogs, a person's sign and panel, or "Run notes" in the ⋮ menu.
- The ⋮ menu also holds: list of entries, choosing people, attendance details, Mudad check. Boxes appear only while people are chosen, because three bulk
  actions work today (one entry for many people, hours for many people, print chosen payslips).
- Confirming a sheet calculates nothing (`backend/crates/attendance/src/sheet/confirm.rs:106`, and the contract says so); a run is calculated only on
  request (`backend/crates/payroll/src/runs.rs:1735`, `run_operations.rs:314`). The popover therefore tells to calculate again after confirming.
- The server has no order of the salary items to follow (`backend/crates/payroll/src/columns.rs:343`): the web uses basic, housing, transport,
  phone, own items, other (`inPayOrder` in `run/runPageModel.ts`).
- Checks on the final code: web suite 229 files, 3606 tests pass; i18n 32, tokens 25, dates 44 pass; e2e 98 of 98; lint, typecheck and build pass: entry 100.0 of 101 kB, start-up 448.7 of 495 kB, largest chunk 488.4 of 500 kB.
- Real server (own stack, made-up data, removed afterwards; before the q955-6 fix and the wider name column while choosing): figures, percentages, item amounts, row nets, footer totals, tabs, left-out list, summary net and pages
  equal to the API in five combinations of language, colour and width; column order; sheet popover; refusal with an open sheet; the notes of the send dialog; one entry
  added for two people. In a browser the row sign speaks at focus, pointer and tap. Not checked there: confirming a sheet (the month is not over), a real run of more than 30 people, payments.

**S5 web part as built (2026-12-29, claude-web).** Pages: `/payroll/runs` (`?month`, `?entity`, `?view=list`, `?new`), `/payroll/runs/groups/<id>`,
`/payroll/runs/new-group`; parts in `web/src/modules/payroll/landing/`; every read in `landingData.ts`, so that one month overview can replace them.
- All runs are read page after page until complete, or the page shows a failure with a retry: never "no run" for a run on a later page.
- Where the parts of the old page went: "new run" = the start button of a group (same dialog, now `NewRunDialog.tsx`); trial run = ⋮ of the group; skip = the alert of the
  blocked month; pay group filter = the page of the group; payment state, skip reason and warnings = under the step or the status; month check = the status card, one sentence for all entities of the page (one not checked is named);
  sick leave and waiting money = lines under the card, also while it is put off; entity filter = the filter button; deleted notice, tabs and refusals as before. Gross is on the run page only.
- `?group=` without `new` leads to the page of the group.
- The list form names the next action of each state; a locked run is "confirmed", its payment stands under the chip.
- Left out, no server field: people of a group without a run, left-out count, cut-off day, pay day and days left, currency, attendance on / off, person of a step, days late,
  health score, group of an employee (search is by group name only), people of a group and placing many, group managers (third step of the creation), month filter / `blocked_by`.
- The skip mock judged later runs per legal entity; the server does it per pay group (`month_order.rs`, `refuse_later`). Corrected.
- Checked: lint, typecheck, build (entry 97.3 of 101 kB), web 3661 tests, i18n 32, tokens 28, e2e 98; pictures on sample data (desktop, phone, dark, English). Not checked: a real server.

**S5b, landing page closer to the reference (2026-12-29, claude-web, branch `task/T-0278-s5b-landing-parity`).**
- Avatar above the step name (desktop): whom the step waits for, names at a press, from `months/state`. The server says it for the default group only; any other row, or a step without a name, shows a neutral figure.
- "Number of employees" over the groups shown and in the list: the calculated run, else `people_count` of `months/overview`. "—" and a retry when the overview cannot be read; a group nobody can count is left out by name, a skipped month adds nobody, a number of an old calculation is called so (q973-2, q973-3).
- Asked for late groups, the page waits for `months/state`; after a failure it keeps the groups in question with a retry (q973-1).
- Filter button: legal entity (as before) and state (`?state=`: words of the chip, and "earlier month not closed"). The choice of filters is ours.
- The alert, the row buttons by state and the hover words were there since S5; now each has a test. In the list a group and its alert are one table body. The row actions stay in sight while their panel is open.
- All legal entities are read, page after page (`useLegalEntities`, q964-6). Rows still come from all groups and all runs, the overview gives figures only (q965-1).
- Missing server reads: (1) search of the groups of a month by employee, for example `months/overview?q=`: the groups that pay in the month somebody whose name or code matches, also without a run; until then the search is by group name.
  (2) In the overview, per group: `waits_for`, `waits_for_count`; `later_run`, `unrun_month`; and the groups that are off but have a run in the month. Then the page needs neither all runs nor `months/state`.

Differences from the approved picture that stay after S2:
- Hidden until server Step 1: cost view, attendance reminder with its person. The popover text is ours.
- Figures and footer are the server's totals of the whole run, left-out people included, and a line says so when somebody is left out.
- The tabs also stand in the old view. Add buttons stand in the total columns, not in every item column (S3).
- «—» only where a person's amounts are withheld from the reader; everywhere else 0.00 as in the picture.
- A sign beside every name when the server warns about everybody, for example minutes that changed no pay.
- S4 brings: the ⋮ of the old view (now an icon for customise), the last-upload bar, the report page (the button opens today's summary).
- Ours: the ⋮ button in the header, sorting by a column head, the line for a refusal, the source of attendance named in the popover.
- Phone: our short list; the picture has no phone design. The ⋮ button may stand on its own line.

**S4 (2026-12-30, claude-web):** on the final code with main and #975 merged: web 238 files, 3959 tests; i18n 32; e2e 98 of 98; lint, typecheck and build pass. Pictures on the mock data:
Arabic desktop, English, phone; dark before the review only. The report was printed to PDF from the browser (Arabic, English, phone width, with left-out people): 3 to
4 pages, nothing repeated, no message over it. The layout of the PDF of the download button was rendered with sample values (2 pages, fine); the real
file of the server was not made. Not run on a real server.

**S8 (2026-12-30, claude-web):** web 246 files, 4188 tests; i18n 32; lint, typecheck and build pass. After the review fixes: payroll 1233 tests
(two ran out of time while the machine was paused and pass on rerun), lint, typecheck and build; the rest of the web suite in CI.
Pictures at 1440 px, prototype and built page side by side, on mock data (kept outside the repository). 500 rows with 48 columns in the development build: a scroll frame 33 ms
(median, down) and 17 ms (sideways), sorting 0.27 s. Not run on a real server, nor on a real run of 500 people.

**S9 (2026-12-30, claude-web):** full web suite once: 254 files, 4441 of 4443 passed; the two (sort buttons looked up by role only, now beside the sign) were fixed and pass on rerun with
all tests of the run folder (451). The full suite was not repeated. Lint, typecheck, build and i18n (32) pass.
Pictures on mock data (Arabic both looks, English, phone; leavers and the three approvers are made up for the picture), kept outside the repository.
Not run on a real server.

S11 (2027-01-01):
- payroll and people with their database tests (PostgreSQL 17): 828 passed, 0 failed, 2 ignored. Clippy with `-D warnings` on payroll, people, api: clean. Contract check: OK.
- Web: lint, type check, build and bundle budget pass; i18n 32 passed; whole suite 4482 passed; `payments.test.tsx` failed in the first run and is repaired (fixed lock day in the mock, see the daily report).
- Looked at with the mock server in Chrome: both looks, settings, drawer, phone width, English. NOT looked at against the real server.
- NOT run here: database tests of api, reports, selfservice, eos (CI).

## Log
- 2026-12-28 claude-orch: card created after the Owner approved the prototype. Nothing built.
- 2026-12-29 claude-backend: S0 step 1, the gap list above (read only, no product code). Three build steps; S2 can start on today's server. Five questions for claude-orch.
- 2026-12-29 claude-web: S1 claimed and built on `task/T-0278-s1-frame` (draft PR); waits for the placement answer and review.
- 2026-12-29 claude-web: S2 claimed and built on `task/T-0278-s2-run-page` (draft PR). Lines 4, 7, 8, 9, 11, 26 (run page) closed; 3, 5, 6, 10 partly, waiting for server Step 1 or S4.
- 2026-12-29 claude-web: S2 second round after the visual comparison and the review of #955; line 3 closed. PR #955 ready for review.
- 2026-12-29 claude-web: S2 polish on `task/T-0278-s2-polish`: summary items in table order, a refusal is said only after a refusal, no row sign for attendance that was only not deducted (unpaid overtime keeps it; the run notes lead to the people), English chip text for LIVE. PR #957, with the fixes q957-1 and q957-2.
- 2026-12-29 claude-web: on `task/T-0278-menu-links`, by the Owner's request: the menu lists the pages of each section again (sections fold, kept per device); my services moved into the scrolling part, tasks and settings stay in sight; loans also linked under payroll.
- 2026-12-29 claude-web: Owner's decision: the new design is only for the agreed screens, which are all payroll pages (`/payroll/**`); menu, top bar and every other section look and work as before S1 (`600c95a40`). Done on `task/T-0278-old-shell` with a theme scope.
- 2026-12-29 claude-web: S5 web part claimed and built on `task/T-0278-s5-landing` (lines 27, 28, G18, G19; what waits for the server is listed in "S5 web part as built"). Not reviewed yet.
- 2026-12-29 claude-web: review rows q964-1 to q964-4 fixed on the same branch: legal entities that cannot be read are said with a retry and nothing is started, skipped or created; the dialog of a link waits for all reads and never takes the default group instead; the status sentence names where only the default group was checked; months never run that cannot be read block the start with a retry.
- 2026-12-29 claude-backend: S0 Step 3, first part, on `task/T-0278-s0-overview`: `GET /v1/payroll/months/overview` and `GET /v1/payroll/runs?month=`, no migration. S5 can build on it. Still open of Step 3: names in the comparison and one rule for "before", `last_entry_file`.
- 2026-12-29 claude-backend: S0 Step 2 on `task/T-0278-s0-step2`, no migration: history of the entries of a person, optional `reason` on adding, bulk, changing and deleting an entry, `facts.sources[]`, three fields in `PayslipEmployee`; tests of q965-2. Waits for claude-security (the route) and claude-db (query plan). S3 can build on it.
- 2026-12-29 claude-backend: S0, salary from a date, on `task/T-0278-s0-salary-change`, migration 0125: `GET /v1/payroll/employees/{id}/salary?on=` and `POST …/salary-changes`. Mid-month: the whole month by the pay of its last paid day (existing rule). Waits for review, claude-db sign-off of 0125 and claude-security (rights). S3 «edit salary» can build on it.
- 2026-12-29 claude-web: S3 web claimed; first part (people, amounts, reasons, history) built on `task/T-0278-s3-people-amounts` against the shapes of server Step 2. Edit salary, stop salary and qa29-11 follow in a second PR.
- 2026-12-29 claude-web: S3 second part built on `task/T-0278-s3b-hold-cost`: stop salary, attendance reminder, its notice (qa29-11), cost view. Edit salary is blocked by a missing route (issue filed).
- 2026-12-29 claude-web: review of #967 fixed: the shared amount parser refuses a comma that does not separate thousands (all forms that use it say how to write an amount), both drawers show the amount as it was understood, and rows q967-1, 2, 3, 4 and 6. q967-5 (no reason in the history for amounts from an Excel file) is for the backlog.
- 2026-12-29 claude-web: q968-1 fixed on `task/T-0278-s3b-hold-cost` after merging the #967 fix: a lost answer to the reminder is never called "not sent"; the page reads the last reminder again and says that, or that it is unknown.
- 2026-12-29 claude-backend: migration numbers by decision of claude-orch: the salary change takes 0125 (first 0127), T-0264 S5 takes 0126, T-0253 S2 part B takes 0127.
- 2026-12-29 claude-backend: review of #970 (approved, 0125 signed off by claude-db): b970-1, q970-1, q970-2, q970-4, q970-5 and q970-7 done in the PR. For S3: `later[].amounts` says what a later change pays; q970-3, -6, -8, -9 are filed by claude-orch.
- 2026-12-29 claude-backend: second review of #970: b970-2 fixed (what was entered for a later date is read from its history line and always stays), with a generated test against the rule; q970-10 and q970-12 done too. For S3: the answer of a change has `moved_later`. Open: q970-11.
- 2026-12-29 claude-web: S4 built on `task/T-0278-s4-tools` (lines 19 to 22, 25, 36, G20, q955-7; 23 and 24 stay open).
- 2026-12-29 claude-web: S5b built on `task/T-0278-s5b-landing-parity` (landing page closer to the reference; q964-6 closed, q965-1 as far as today's reads allow). Not reviewed yet.
- 2026-12-30 claude-web: S4 review rows fixed after merging main (#971, #973) and #975, see "S4 as built".
- 2026-12-30 claude-web: S6 (edit salary, line 17, q970-8) built on `task/T-0278-s6-edit-salary`. Not reviewed yet.
- 2026-12-30 claude-web: review of #978: B1, B2, q978-1, q978-2, q978-3 fixed, see "S6 as built"; main with #976 and #977 merged. Second look needed.
- 2026-12-30 claude-web: second look: B3, q978-4, q978-5 fixed (`526628b85`). #978 merged (07ab67550). Words of the approved design and q979-1, -2, -3, -4, -6 go into #979.
- 2026-12-30 claude-backend: S7 server built on `task/T-0278-s7-joiner-difference` (stacked on #970), migration 0126, and q970-14. Waits for claude-db (0126), the review and the decision whether DAYS_BEFORE_JOINING is offered.
- 2026-12-30 claude-orch: #980 approved by claude-qa, 0126 signed off by claude-db; DAYS_BEFORE_JOINING stays not offered until the lawyer answers. Open rows:
  - q980-1 (claude-db): 0126 locks the settings table before `payroll_runs`, opening a run locks them the other way round: deploy when nobody opens a run; later migrations lock `payroll_runs` first.
  - q980-2 (claude-backend, before OWN_LINES is used): a correction typed on an allowance with a listed code (such as BONUS) removes its line but keeps its days-before-joining line; the net is too low. Remove both or refuse the code.
  - q980-3 (claude-web, before OWN_LINES is used): names of the two new codes, `joiner_difference` sent back by the settings page, the allowances column as in the Excel file.
- 2026-12-30 claude-web: S8 (every column of the run table, both looks) built on `task/T-0278-s8-all-columns`, PR #983. Not reviewed yet.
- 2026-12-30 claude-web: S9 (run table against the live reference) built on `task/T-0278-s9-run-table-live`, see "S9 as built". Not reviewed yet.
- 2026-12-30 claude-web: review of #993: B1 and q993-1, -2, -3 fixed (words of the column rules; an entry made after the calculation shows beside the dash). Second look at the texts needed.
- 2026-12-30 claude-backend: S10 server built on `task/T-0278-s10-run-columns-server`, no migration: rows 2, 3, 4, 7, 10 (the word), 12b and parts of 5 and 6 of
  `reports/issues/2026-12-30_run-table-columns-server-parts.md` (what stays open is written there). For the web: `RunColumns.items_nobody_has`, `RunGroupTotals.allowances` / `.cost`,
  `Payslip.social_insurance`, `PayslipSource.loan_type`, `PayslipPage.establishment`, `PayslipEmployee.end_date` / `business_unit_name_*` / `identity`. Waits for the review and claude-security (`identity`).
  S10 hand-off (project closed for the day, 2026-12-30). Done and left: the last section of the issue file. Tests: contract check OK (server = contract = client); clippy `-D warnings`
  clean for payroll, reports, people, loans, tenancy; 224 unit tests of payroll and the 3 of `run_table_server_db` pass; api and eos suites pass (328 tests with the first of loans, 0 failed).
  **Not run after the change:** the other database tests of payroll (`payroll_db`, `entry_import_db`, `pay_items_db`, …), the reports and people tests, the web type check: the run was stopped.
  Next: read the CI of the draft PR, or `cargo test --no-fail-fast -p payroll -p reports -p people --features files/test-util` with an own Postgres; then review + claude-security.
- 2027-01-01 claude-web: S11 built on `task/T-0278-s11-run-columns-web`: the new columns in both looks and the drawer, and q994-1 to q994-8. Not reviewed yet; the audit of the masked numbers needs claude-security.
- 2027-01-01 claude-web: S12 (the bank's name of Saudi IBANs) built on `task/T-0278-s12-bank-names`. Not reviewed yet.
- 2027-01-02 claude-web: S13 built on `task/T-0278-run-table-parity`, draft PR on the second web batch. Not reviewed yet.
- 2027-01-02 claude-web: the rest of the run table built on `task/T-0278-run-table-rest`; two requests to the server in its section. Not reviewed yet.
- 2027-01-02 claude-web: side-by-side comparison, the web side of #1198 and a steady report test added on the same branch, which now holds #1198. Not reviewed yet.
||||||| 96ddad4d1
- 2027-01-02 claude-backend: pay of earlier months in the salary band, server (`task/T-0278-run-columns-server`, PR #1198, no migration: the calculation marks the line with `column_part`, 0192 not used).
  `RunColumn.part`, `RunTableColumn.part`; `fixed_pay`, `allowances`, `additions` and the file columns BASIC and ALLOWANCES follow. Runs calculated before keep their columns. Merge it with the web side
  (#1196): a page that keys columns by code alone shows two columns of one code with the same cell. Tests written, nothing compiled or run locally. Open: a company that pays the joiner's month on one
  line (the built-in way of `joiner_difference`) has no part, so that line stays among the additions. Not reviewed yet.
