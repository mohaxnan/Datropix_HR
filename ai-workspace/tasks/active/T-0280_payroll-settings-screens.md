# T-0280 — Payroll settings to the approved design

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | The company sets up its payroll itself, on the pages the Owner approved on 2026-12-29, and the run follows those settings |
| Role | claude-research (law check) → claude-db, claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | ACTIVE — S0 done 2026-12-29 (law check, ADR-0018); the web starts after T-0278 S1 |
| Priority | P1 |
| Size | L (6 slices) |
| Depends on | T-0278 S1 (shared page parts); T-0250 S2–S4, T-0251 S1–S2 and S5 (server parts, not repeated here) |
| Reviewer | claude-qa; claude-db for a migration; claude-ux for the comparison with the design; the Owner sees each slice in the demo |
| Branch | task/T-0280-s<N>-<slug> |
| Created / Started / Done | 2026-12-29 / — / — |
| Source | Approved prototype and acceptance lines G1–G17: (private: Datropix_HR-private/ai-workspace/knowledge/design/payroll-run-prototype-v3/ACCEPTANCE.md). The builder reads it first; nothing from it is copied here. |

## Goal
A payroll officer changes how pay is worked out without asking us: groups, pay items, formulas, end-of-service bases and hour rates.
Every choice reaches the run, and no choice pays less than the law.

## What is already carried by other cards (do not build it twice)
| Part | Card |
|---|---|
| Groups, cut-off day and pay day, approval path per group, moving people | T-0250 S1 (merged), S2, S3, S4 |
| Day basis, on / off per attendance deduction, wage basis per rule, people responsible for a group | T-0251 S1 (merged, only today's values offered), S2, addition |
| Calculation rule per pay item, stored as data | T-0251 S5 |
| Create a group, page of a group, run report | T-0278 S4, S5 |
| Loan types and loan policy | T-0279 S4, S5 |

This card builds the pages over those parts, and the server parts nobody carries: currency and attendance sheet switch per group and payslip
sharing (S1), what S2 lacks (checked against the code first), S4 and S5.
Where group settings appear in T-0278 S5, that slice only links to the pages of S1 here.

## Decision (claude-orch, 2026-12-29)
T-0251 S5 left open whether the company picks a ready rule (A) or edits rules (B). The Owner approved a page with a formula editor, so the
target is **B**. An ADR comes before the build. It fixes:
- a formula is a stored list of known parts (pay items, numbers, + − × ÷, brackets), checked and worked out by the server; no free
  text is ever run;
- division by zero, circular use of items, rounding (integer halalas) and the size limit;
- versions (q950-2, one rule for all payroll settings): a run that was not sent is marked for a new calculation and takes the settings in
  force then; from sending on it keeps its values. This changes T-0251 S1 and the triggers of migration 0114, in T-0251 S2;
- q950-2a: a run that was ever locked keeps the settings it was locked with, also after a reopen. A run returned before locking takes the
  settings now in force, and the approver sees which settings changed since it was last sent. One test for each case;
- the legal floor is checked per rule at saving, and again per employee in the calculation.

## Slices
- **S0 — law check and ADR. DONE 2026-12-29** (`research/2026-12-29_T-0280_payroll-settings-law-check.md`, ADR-0018). For each base (end of service, leave pay and leave balance, Art. 77, overtime, daily and hourly deduction): the
  limit the law sets, with its source: the **lowest** value for what is paid, the **highest** for what is deducted. Then the ADR above.
- **S1 — settings menu and group pages.** Menu with search, group cards, the four parts of a group. Payslip sharing (on / off, days after the
  pay day, e-mail) is new on the server.
- **S2 — pay items.** Allowances, variable pay and deductions in one place: add, edit, on / off, delete. An item with amounts in an open run
  is not stopped or deleted. A new item is a column of the run.
- **S3a — server, 2027-01-01:** one setting per item for the company or a pay group (switch, payment way, way of working out, formula, one version) and the engine of
  ADR-0018 with Amendment 1. Nothing in a calculation changes until an item has a formula of its own.
- **S3 — formula editor** on the rules of T-0251 S2 and S5: search of variables, operators, the sentence of the formula, clear errors.
- **S4 — end of service and leave settlement:** a base for each settlement part per group, the sheet condition, minimum leave days. Server and web.
  First step, server: `EosRules::problems` (`backend/crates/eos/src/rules.rs`) accepts a base without fixed allowances, rates of 0 and any
  resignation fraction. It gets the legal limits of ADR-0018. The minimum leave days hold for asking the leave pay ahead, never for the
  payout at the end of service.
- **S4a — server, 2027-01-01:** the last wage counts every recurring allowance of the company's list valid on the last working day: award, leave balance, notice,
  Art. 77 and the liability report, through `eos::wage::last_wages` (ADR-0018, law check rows 1 to 3). No rule of a company leaves them out. Open, each needs a decision:
  - s4a-1 **Amounts with a formula: done 2027-01-01** (claude-orch: ADR-0018, limits table "full wage or higher", and law check row 1). Housing and every allowance count what the
    formula gives for a full month, housing never below the contract; the formula in force when it is calculated, of his pay group or the company. One that depends on the days
    worked counts the full month. FORMULA_STOPPED: the amount entered stands in, the draft and the report say so, the settlement is not sent (409 `wage`).
  - s4a-7 **Conditions q1007-5 and q1007-6: done 2027-01-01.** A settlement whose last day no contract covers is not sent (409 `wage` NO_CONTRACT). Each part
    keeps the amount entered next to the result; a formula changed after the sending moves nothing and its approval confirms, another amount entered sends it back to DRAFT.
  - **S4b — server, 2027-01-01, rows of the review of #1006 (branch `task/T-0280-s4b-eos-rows`), no migration.** q1006-3: overlapping rows of one allowance are one part with their
    sum. q1006-4: a sent settlement without parts compares the wage of the award, the leave balance and the exit lines. q1006-8: ADR-0018 point 7 corrected, and the
    liability report says when a past date uses the formulas of today (`formulas_of_today`). q1006-9: `formula_stopped_count` and its note at the totals.
    s3w-12: `cost` and `net_plus_employer` leave out loans paid out and are not lowered by installments taken back; `loan_payouts` and `loan_installments` are sent
    apart. An ADVANCE_RECOVERY that HR entered by hand counts as money returned too.
  - **S4b — web, 2027-01-01, rows of the review of #1010.** B1 done: in the cost view of the run page the additions are without `loan_payouts` and the deductions without
    `loan_installments`, for this run and the last one, so the shown parts add up to the shown cost; both sums stand in a line below (only when not zero) and their items are
    not in the breakdown; the net view is as before. The report of the run (screen and print) names them under its cost too (the loan part of q1006-10). q1010-2 done: the
    sentence under the cost, and the sign of the column "cost", which said "less every deduction". q1010-3 done: the mock counts as the server does and sends both sums.
    q1010-7 done 2027-01-02: two tests of a person left out of a run with loans (only a loan payout: items shown; an installment and an absence: not shown).
  - Open, with owner:
    - q1006-5 (server, letters) The letters name basic + housing + other as the total and leave out the allowances of the list.
    - q1006-6 (LAWYER) A formula amount ÷ 30 × days in service gives 560 of 600 in February, and so lowers the last wage: may it?
    - q1006-7 (server and web) A hint on the settlement when allowances changed in the last months before the last day.
    - q1006-10 (claude-web) Liability report: show `formula_stopped_count` and `formulas_of_today`. The part about loans under the cost of the run page is done, see B1 below.
    - NO_CONTRACT does not lock HR out: read 2027-01-01, `POST /v1/people/employees/{employee_id}/contracts` and the change of a contract do not look at the employee's status, so a
      contract can be added for somebody who left (server; whether the web still shows the button then is not checked). For a non-Saudi it must be a fixed term.
  - Review of #1010, done on the S4c branch: q1010-1 (text of `loan_installments`), q1010-4 (README), q1010-5 (parts compared by code), q1010-6 (test of `formulas_of_today`).
- **S4c — server, 2027-01-02: loan policy and types of loan per legal entity (branch `task/T-0280-s4c-loan-policy-entity`, migration 0137).**
  - Was there since T-0279 S4 / S5: the wage basis, one active loan, types with a switch and payout ways, `version` and STALE_VERSION on a type; all for the whole company. New: 25 wages
    (was 24), the values per legal entity, their reading by requests, the picker's list, the rights per entity.
  - **Open loans:** nothing of a loan that was asked for changes, waiting for approval or running: amount, schedule, payout way.
  - **He moves to another entity:** his loans keep their terms; the next request reads the new entity. The ways a loan that is not paid yet can be changed to are those of his entity now.
    His open loans count for "one active loan" wherever they were asked for.
  - An entity states 1 to 25 wages; "no limit" is only the company's (0), and an entity that states nothing follows it.
  - `loans.advance_enabled`, amounts, installments, service, probation and the consent stay the company's.
  - s4c-1 (claude-web) Picker of the legal entity, the three values and the types table per entity, list up to 25 (`loanPolicy.ts` has 24). The request form
    sends the chosen `employee_id` to `GET /v1/loan-types`, not his entity: a team leader gets 403 for the entity. `loan_count` is null for a manager of one entity. Done in the web part, see Evidence.
    sends the chosen `employee_id` to `GET /v1/loan-types`, not his entity: a team leader gets 403 for the entity. `loan_count` is null for a manager of one entity.
  - s4c-2 (claude-db) 0137 signed, sha256 in `backend/migrations/AREA.md`. (claude-security) Read the right per entity: `loans.loan.manage` with scope LEGAL_ENTITY now changes that entity's loan settings.
  - s4a-2 **Agreement of Art. 86.** There is no place to record per employee, with its date, that commissions stay out of the award. Until there is one a monthly
    commission counts. It always counts in the leave balance.
  - s4a-3 **Money of one month** (a commission or another addition entered in a run) is not in the wage: the law check found no method for basic plus commission (LAWYER).
  - s4a-4 The notice a worker owes (Art. 76) is worked out from the same full wage, so this debt rises too, as the notice pay does.
  - s4a-5 The list of settlements does not say WAGE_CHANGED, only the settlement and its document do. Web: show `wage_parts` and the texts of WAGE_CHANGED, FORMULA_STOPPED (also in the report) and the refusals 409 `wage` FORMULA_STOPPED and NO_CONTRACT.
  - s4a-6 Settlements confirmed before keep their amounts. The PR has the query that names those with a lower wage; a correction is for the Owner and the lawyer.
- **S5 — hour rate policies:** hours a day, one default, people on each policy. Overtime uses it up to 8 hours, lateness and early leave use the real day (ADR-0018). Server and web.

## Rules
- The acceptance list is the scope; each line closes with its PR and a picture.
- Approval per group (q950-5): switched off means the company's own approval path applies, never "no approval". A person always approves money.
- A payment base below the law, or a deduction above it, is refused by the server, which answers with the legal one. The screen shows it in plain words.
- Every change is audited with old and new value. Read and change rights as for today's payroll settings.
- A setting with no effect on the server is not shown. No dead button.
- What the acceptance list marks as unseen is compared with the reference before it is built.

## Files / areas locked
- `web/src/modules/payroll/**` and `web/src/modules/settings/**` (after T-0278 S1), their mocks and `packages/i18n/locales/{ar,en}/`
- S1, S4, S5 server: `backend/crates/payroll/src/**`, `backend/crates/eos/src/**`, routes, `contracts/openapi.yaml`, generated client
- Migrations: numbers given by claude-orch when a slice is close to merging

## Acceptance criteria
- [ ] Every line G1–G17 of the private list is closed with its PR and picture, or dropped by the Owner in writing.
- [ ] With untouched settings every existing payroll and settlement test is green without change.
- [ ] A changed formula changes the open run after a new calculation; a sent or locked run keeps its amounts.
- [ ] A base below the legal floor is refused for end of service, leave pay, Art. 77 and overtime (one test each).
- [ ] A daily or hourly deduction above the legal maximum is refused (one test each).
- [ ] With the group's approval switched off, the run still needs the company's approval path.
- [ ] An invalid formula is refused by the server too, not only by the page.
- [ ] A setting of one group does not change another group's run.
- [ ] Isolation test for every new table; permission matrix row for every new route.
- [ ] The Owner accepted the pages in the demo.

## Evidence (filled by owner before moving to review/)
**S1, web part (claude-web, 2026-12-30, branch `task/T-0280-s1-settings-menu`).** Pictures beside the prototype are with claude-orch, not in this repo.

| Line | State | Why |
|---|---|---|
| G1 | done | Menu with search and the way back on all payroll settings pages |
| G2 | partly | Cards with people and settings. No currency: a group has none on the server |
| G3 | partly | Name (both languages), on / off, the day rules. Cut-off day, pay day, currency, sheet per group: no server field. The company's attendance source is shown, read only |
| G4 | not | No server field |
| G5 | partly | The setting is there; the server offers "always 30" only (`offered_day_bases`), so there is nothing to choose yet |
| G6 | partly | Search, department filter, add several, remove. The list is that of the latest calculated run. Who cannot be moved is said after the try, per person |
| G7 | done in S1b | Switch and ordered approvers per group (T-0250 S3) |
| G8 | done in S1b | People and roles per group; see the open line there |
| G9 | partly | Four links; the other two targets (allowances, loans) have no page yet |
| G10 to G17 | not in S1 | Only today's pages under the new menu: names of additions and deductions, insurance rates, end-of-service rules, hours of the overtime rate |

Missing server parts, field by field: `reports/issues/2026-12-30_pay-group-settings-server-parts.md`.

**S1, server part for the group page (claude-backend, 2026-12-30, branch `task/T-0280-s1-group-data-server`, stacked on #984, migration 0128).** Done / next:
- [x] 1. Two reads: `GET /v1/payroll/pay-groups/{id}/members` (whom the next run pays; `who=OTHERS` = who can be added; `movable_from`) and
  `GET …/candidates` (who can be chosen as approver or manager). `expected_pay_group_id` when somebody is moved (q976-1).
- [x] 2. Payslip sharing: on / off, days after the pay day (without one: after the lock), e-mail yes / no. `GET / PUT …/pay-groups/{id}/settings`.
  The e-mail has a ready path: it says only that the payslip is ready, with a link. `email_ready` says whether the company sends it.
- [x] 3. Attendance source per group; a run keeps the one it was opened with. A run whose group states nothing follows the company live, as before.
- [x] 4. Pay day 1-31, the last day in a shorter month: `pay_date` on the run, the month overview; `pay_day` on the group. No amount changes.
- [x] 5. Day bases: **CALENDAR_DAYS is not offered**, the calculation is not ready for it (ADR-0018). Missing:
  - February: a deducted day would be divided by 28 or 29. The ADR wants at least 30 for a deducted day, at most 30 for a paid one.
  - Fixed 30 still stands in: corrections of an earlier payslip, the sick review, attendance differences of an earlier month, and the
    day divisor printed on the payslip (`work_days.rs`). These must take the basis of the run they correct.
  - Then money tests for February, 30 and 31 days, and `OFFERED_DAY_BASES` gets the second value.

- [x] 6. From the review of #984: q984-1 a new hire who only fills his file is no manager or approver (code, database trigger, candidates);
  q984-2 who may not open approval requests is refused as approver (`CANNOT_DECIDE`, as when a step is handed over) and marked `can_decide: false`;
  q984-6 managers stay in the order saved.

**Rows left by the review of #987** (B1, q987-1, q987-2 and q987-5 are done)

| Row | For | What |
|---|---|---|
| q987-3 | claude-backend | Sharing turned on after the lock shows the payslips without the notice that they are ready |
| q987-4 | claude-backend | A run already shown, reopened and locked again after `share_after_days` was set, is hidden again until the new day |
| q987-6 | claude-backend, claude-web | The attendance sheet page shows the company's attendance source, also when a group uses another |
| q987-7 | claude-db | Approvers have no database guard against a pre-hire membership; the code refuses it |

**What the cut-off day (T-0250 S2) needs, not built here:**
1. An attendance window per group: today a run and its confirmed sheet are one calendar month of a legal entity. The sheet must be
   confirmed and read by date range, also over two months, with two groups of one legal entity having different windows.
2. The run stores its window (from, to) when it is opened, and the payslip facts name the days read. Salary, joining and leaving stay on
   the calendar month; only absence, lateness, overtime and unpaid leave follow the window. The Owner should confirm that split.
3. Every day is in exactly one window: first month after a change (a short or a long window), last salary of a leaver (days after the
   cut-off go into it or into the settlement), first month of a joiner.
4. A person moved between groups with different windows: name the days that would be paid twice or not at all, and refuse or settle them.
5. A change counts from the next month without a run, and is refused while a run of the group is open; reopening keeps the old window.
6. `PayrollLocks` (a schedule or punch change inside a locked month), attendance differences, the estimate and the run gate work by month
   and legal entity: each must ask for the window of the group.
7. Money tests: no day lost or paid twice over twelve months, for cut-off 1, 19, 28, 31, February, a change, a move, a leaver, a reopened run.

**S1b, approvers and managers of a group, web part (claude-web, 2026-12-30, branch `task/T-0280-s1b-group-roles-web`, PR #986, on top of #984).**
Closes G7 and G8 of the page. Pictures are with claude-orch, not in this repo.

| Part of the page | Element | State |
|---|---|---|
| Collaborators and roles | Card of the approval chain, switch with title and helper text | built now |
| | Rows with number, handle, person, delete; add approver | built now: mouse, finger, arrow keys, or a small menu |
| | Switched off | our rule: the company's path applies, in one line with its link |
| | Card of the managers: person, role, delete; add colleague | built now |
| | About the roles | built now, from the server's list |
| | Photo of the person | needs the server; the first letter stands there |
| Details | Name (both languages), rename, legal entity, on / off | have |
| | Cut-off day, pay day | needs the server |
| | Payment currency | built now, read only (one for the company); per group needs the server |
| | Attendance sheet | have, read only with its link; per group needs the server |
| | Payslip sharing: switch, days after, e-mail | needs the server |
| | Day basis: 30 days or calendar days | have; the second choice needs the server |
| Payroll employees | Title, add employees, search, choose all, remove, names, empty state | have |
| | Filter | have, by department |
| | Who is in the group now | needs the server; today the people of the latest calculated run |
| Calculation | Variable pay, deductions, leave settlement, end of service | have |
| | Allowances, loans | have, since S1c: the tabs of S2 (PR #985) |

Saving: each list by itself against one version. Two people at once: the other's list is shown and the reader decides. A lost answer: the page reads again and says saved, not saved or not known.
Somebody without access is marked and must go before the switch is turned on. Leaving with unsaved changes asks. A reader without the right has no control.
Checks: see the report `2026-12-30_claude-web_T-0280-s1b.md`.

**S1d, the people and the data of a pay group (claude-web, 2026-12-30, branch `task/T-0280-s1d-group-data-web`, on top of #988 and #987).**

| Element | Now | Missing, and why |
|---|---|---|
| Group card | name, employees, currency with flag, «الإعدادات» | The currency only for who may read the company settings. On Windows the flag shows as two letters. The browser tab carries the app's name on every page, so no title per part |
| Data: names, legal entity, state | have | – |
| Data: pay day | have; last day in shorter months, changes no amount | Cut-off day: not shown, the server cannot do it yet (T-0250 S2) |
| Data: currency | have, read only | One for the company |
| Data: attendance | switch and source, "as the company" names the company's value | – |
| Data: payslip sharing | switch, days after the pay day, e-mail, `email_ready` said | – |
| Data: day basis | have | Calendar days: not shown, not offered by the server |
| People: add, move, counter, selectable rows, number with # | have | The counter says how many are shown; the chosen number stands at "remove" and in the panel. |
| People: month, search, department, remove | have, more than asked | Department and group filters: `…/members` has none |
| Approvers, managers | have; candidates of the group, `CANNOT_DECIDE` at the person, saved order, who decides on the sender's own run | Photo: the server gives none. Managers have no handle to reorder them |
| Calculation: six rows | have | – |
| Pay day on the run, the month and the group's runs; day of sharing on a locked run; bank file proposes it | have | – |

Rows of #988: q988-1 (next month by the group of the run, own sentence for 403 and for a month never run), q988-2 (payment on the payslip per role), q988-3 (who decides when the only approver sent the run): done.

Review of #989: a saved move of the chosen month is named and replaced only with a checkbox; one of a later or an earlier month stays and is said (`payGroups/savedMoves.tsx`, one code for add, move and remove). q989-1, q989-2, q989-3 done.

**Evidence S1d:** see `reports/daily/2026-12-30_claude-web_T-0280-s1d.md`. Entry file 98.2 of 101 kB (`ApiStatus` is loaded apart).

**S1c, a role in a pay group works in the web (claude-web, 2026-12-30, branch `task/T-0280-s1c-group-rights-web`, PR #988, on top of #986, #984 and #985).**
Rights are asked per group (`payroll/groupRights.tsx`), by the company's right or by the role in that group (`GET /v1/payroll/my-pay-groups`). Who has neither sees what he saw before.

| Role | Menu, his groups, runs, payslips | Start, calculate, send, enter amounts, lock | Files (bank, PDF) | Record payments | Day basis of the group |
|---|---|---|---|---|---|
| Payroll admin | yes | yes | yes | yes | yes |
| Run executor | yes | yes | yes | no | reads |
| Run viewer, payroll accountant | yes | no | yes | no | reads |
| Payment officer | yes | no | no | yes | reads |

Closed to every role, no button and no link: reopen, delete, skip month or items, the entity's month check, carry a salary, holds, corrections, open payments and differences, pay components, moving
people, new or renamed groups, approvers and managers, sick review, pay history, insurance, company settings.
Another group, one that is not there, and a closed page answer alike. Roles late: loading. Roles not read: error with "try again", never "no access". A role taken while the page is open: the page closes, or the button goes,
when the window comes back or the server refuses. An approver without a payroll right decides from the request; the link to the run is there only when the server opens the run for him.
What the server refuses to a role and the page does without: the issue file, lines 11 to 23.

**S2, web part (claude-web, 2026-12-30, branch `task/T-0280-s2-pay-items-web`, PR #985).** Pictures beside the prototype are with claude-orch, not in this repo.

| Line | State | Why |
|---|---|---|
| G1 | done | The settings home has the same menu; its search finds pages, lists and single settings |
| G9 | done in S1c | The allowances and loans tabs exist, and `payGroups/GroupCalc.tsx` links to them |
| G10 | partly | Four of five tabs. Works: edit, join, stop and use again a company name; on / off for lateness, early leave, short hours and the salary advance; the loan policy. No server part: add, delete, own descriptions, allowances as a list, loan types, other expenses |
| G11 | since T-0278 S8 | A new name still comes into being with its first entry in a run |
| G12 | partly | On / off for the whole company, not per group. The formula is shown in words, read only |
| K3 | not | No loan types on the server (T-0279 S4) |

Done: settings home, menu, four tabs, tests, pictures. Next: the server parts, in the order of
`reports/issues/2026-12-30_payroll-settings-element-list.md`.

Also in #985: the settings menu on every settings page (only the menu and the way back; the content of those pages is unchanged) and a form for a new
version of the insurance rates.

**S2, server part (claude-backend, 2026-12-30, branch `task/T-0280-s2-pay-items-server`, stacked on #987, migration 0129). Design:**
1. One route family `/v1/payroll/pay-items` over what exists; each kind keeps one store. Read `payroll.run.read`, change `payroll.component.manage`.
2. ADDITION / DEDUCTION: the company's names (`payroll_entry_names`, 0041 / 0044 / 0054) get a description and a version. Typing a name in a
   run still makes one; now it can also exist before its first entry.
3. ALLOWANCE: there was no list, only rows per employee. New `payroll_allowances`, one row per code. The employees' rows
   (`payroll_pay_components`) keep code, amount, dates and own name and point to their item. Backfill: each code in use, with its newest name.
4. Ready types (BONUS, TRAFFIC_FINE ...) stay in the code; `payroll_ready_entry_types` holds only "off" and the own description.
5. The contract's basic, housing and other allowances are shown first, locked: they are changed in the contract.
6. Way of working out: `FIXED_AMOUNT`, the only value today. A formula (T-0251 S5) will refer to an item by its `id`.
7. Two ready allowances: transport and commission; renamed and switched off like the others, not deleted.
8. Off: offered nowhere, refused for a new entry or for one more employee (`NAME_STOPPED`). Refused while an open run (DRAFT, CALCULATED)
   has an amount of it: 409 `IN_OPEN_RUN` with those runs (G10). So switching off never changes an entry or an amount. Runs that were
   sent keep theirs, also when returned. An employee who has the allowance keeps it until it is ended in his salary.
9. Delete: only a company item that nothing ever used; ready and contract items never (409). The database refuses it too.
10. Rename: open runs show it after a new calculation (they are marked). The calculation writes the item's name on the allowance line, as it
   does for typed names, so a sent payslip never changes its words. The own names on the employees' rows stay as older payslips print them.
11. A new deduction from this page states what allows it (Art. 92); one that has a basis does not lose it. Names typed in a run: as today.
12. Every change: `expected_version`, audit with old and new values (names and description too; of HR's note only that it changed).
13. The release before 0129 keeps working: a trigger makes the item for an allowance it writes; versions are raised by a trigger.
14. `PATCH /v1/payroll/company-entry-names/{code}` stays for the web of today, with its rule of today, until the page moves to the new routes.
15. Checked against the live page (private repo, reading of 2026-12-30). `section` says where an item stands: FIXED, REMAINING (allowances) or
   VARIABLE; it follows from the item, no column. Allowances are one list for the company; additions and deductions are shown there per pay group.
   0129 does not change for that: names and codes stay the company's, so the same item is one column and one line in every group. When the
   difference between groups is known, a later migration adds a table of (pay group, kind, code) that holds only what differs. The lines that
   the calculation makes from attendance (overtime, lateness, absence ...) are not items: their switches stay in the attendance rules.
16. One code is one item with one name. Until now two employees could have two names for one code; the run and the salary page now show the
   name of the list (for TRANSPORT the printed one), payslips calculated before keep their words. No foreign key from the employees' rows: two
   triggers under the lock that already gives out the codes make the item and keep it (the way of `payroll_entry_names`).

| Element list | Now on the server |
|---|---|
| D4, D5 | TRANSPORT and COMMISSION_ALLOWANCE are ready allowances in section FIXED, with a switch. Both start switched on |
| D6 | Names and description editable; way of working out is shown (`calculation`: FIXED_AMOUNT). BASIC, HOUSING and OTHER are read only, without a description |
| D7, D8 | The list exists, `createPayItem` adds to it: Arabic name, English name, description |
| D9 | Not built (T-0251 S5); the item's `id` is there for it |
| F4, F8 | Description for every addition and deduction, ready or own |
| F5 | `createPayItem`, before the first entry; a deduction states its legal basis |
| F9 | `deletePayItem`, only while unused |
| F11 | Ready types switched off and on |

Checked with every row of the live page (scratch test, not in the repo): all allowances, additions and variable deductions are storable with both
names, description and state, except two variable deductions called like lines the calculation writes itself (absence, social insurance):
RESERVED_NAME, the rule of T-0180. A company that brings such a row gives it another name. The formula of basic salary and housing is not storable.

Tests, all green on the merge with #987 at 19360574a: payroll and files 617, db 111, reports 74, `tests/isolation` 38, permission matrix 10, contract check, clippy, type checks of
the web, restore drill. The same run before and after 0129: `pay_items_migration_db.rs` (amounts taken from the release before). After the fix of B1, on main with #987: payroll 573 (without the
files crate), permission matrix 10, clippy, contract check. Not run here: the other crates and the web's own tests (CI). 0129 sha256 `8501d65128c12cef72a68d2606fa8245a033e9ce7f5467fbdba019ca49155913`.

**S2, web on the pay items of #990 (claude-web, 2026-12-30, branch `task/T-0280-s2-pay-items-edit-web`).** Rows D3 to D9 and F4 to F11 of the element list say what is there.
The tabs allowances, variable pay and deductions read `/v1/payroll/pay-items`; add, edit, on / off and delete go there too. Joining two names keeps its own route.
- A save without an answer is looked up in the list: saved, not saved, or not known. Of somebody faster, his values are shown and the rest of what was typed stays.
- `may_change: false`: no control, except joining for `payroll.run.manage`, as the server allows it.
- Not here: formulas (T-0251 S5), items per pay group (the server has one list for the company), loan types (T-0279 S4).
- **The old PATCH of the names cannot go yet:** `/payroll/names` still uses it, for who may prepare runs and not change pay components. To decide: that page moves to the new routes
  (then those people lose rename and stop), or it goes. Until then a name can be stopped there while an open run has an amount of it, which the new route refuses.

**Rows left by the review of #992** (q992-1 to -4 and -7 are done)

| Row | For | What |
|---|---|---|
| q992-5 | claude-orch, then claude-backend | An addition or deduction that is off is still offered and accepted in the correction of an earlier payslip (`corrections.rs`). Decide whether that stays; the page now says so |
| q992-6 | claude-web | `payroll.component.manage` without `payroll.run.read` opens the page, and the item cards show a refusal |
| names page | claude-orch | `/payroll/names` stays as it is, on the old PATCH. The route goes only when that page moves or goes; until then a name can be stopped there while an open run has an amount of it |

**Rows left by the review of #990** (claude-db: 0129 signed off; B1 fixed: a sent code with the name of another allowance is refused, the older name of a renamed
one makes a new item; q990-3 fixed)

| Row | For | What |
|---|---|---|
| q990-1 | claude-db, before 0129 meets real company data | List the allowance codes that carry more than one name and separate them: the backfill gives such a code one name |
| q990-2 | whoever deploys 0129 | It locks the allowances of the employees against reading too, and can deadlock with a running salary change. It rolls back whole: run it again (AREA.md) |
| q990-4 | claude-backend | The old route for company names can still take a legal basis away, and a name typed in a run has none. Close it when the page moves |
| after the page moved | claude-backend | Remove `PATCH /v1/payroll/company-entry-names/{code}` |

Open questions for claude-jisr (forms and effects that were not looked at):
1. Which fields do the forms for an allowance, an addition and a deduction have? Are both names required, is a legal basis asked?
2. What differs per pay group in additions and deductions: the state only, or names and rows too?
3. What happens to the employees who have an allowance when it is switched off, and to amounts in an open run?
4. Can a used item be deleted? Can a ready row be renamed or deleted?
5. Does "fixed" against "remaining" change insurance or the end of service?
6. Is commission off in a new company?

**Rows left by the review of #985**

| Row | For | What |
|---|---|---|
| q985-5 | claude-web | Switching early leave or short hours on and off again leaves `NONE`, never "not set", so the reminder on the attendance sheet ends. The question before the switch does not say so |
| B1, comment | claude-backend | `backend/crates/tenancy/src/settings.rs`, comment over the loan policy keys: "a change applies to new requests only" is not true for `loans.max_postpones_per_year`, `loans.max_installments` and `loans.max_installment_pct` (`loans/src/lifecycle.rs`, `consent.rs`). Comment only; not in #985, because any file under `backend/` starts the Rust jobs of the CI |

**S4a, web part (claude-web, 2027-01-01, branch `task/T-0280-s4a-eos-web`, on top of #1006 and #1008).**

- q1006-1: both rules tabs say that every monthly allowance counts and a formula counts its full-month result; OTHER reads "other allowances of the contract".
- q1006-2: the settlement page and its print list the parts of the award's wage (`wagePartsOf`), what was entered under an amount from a formula, and the wage of the leave balance where it is another one. A settlement without `wage_parts` shows none of it. Texts for WAGE_CHANGED (another one once it is sent) and FORMULA_STOPPED, also in the liability report; NO_CONTRACT says that it blocks; the 409 `wage` has its own sentence. The warnings are not printed any more.
- q1008-8: the list says that nobody knows whether the way of working out was saved. q1008-9: the text of "fixed value" of housing says that it pays what the ready formula pays.
- Review of #1012, done 2027-01-02: q1012-1 a sent settlement whose wage is another one now no longer says that the wage changed (it may have been calculated before the
  allowances counted). q1012-2 two parts with one code are both shown, and "what the formula gives" only where a formula is certain. q1012-3 a confirmed or cancelled settlement shows
  the facts about its amounts, not what was to be done before. q1012-4 the mock counts OTHER for the award as the built-in rule does; `otherInAward: false` is a rule that leaves it out.
- NOTICE_CONFIRMATION_TAKEN_BACK and PAID_BEFORE_LAST_DAY had no text, so the settlement showed their codes: texts added in S4c. The second one is shown on a confirmed settlement: a payment is recorded only then.
- q1012-6, done in S4c: a confirmed settlement keeps NET_NEGATIVE and ATTENDANCE_DIFFERENCES_OPEN with its link, the second with a text of its own; a cancelled one shows neither.
- Found, not changed: NOTICE_CONFIRMATION_TAKEN_BACK and PAID_BEFORE_LAST_DAY have no text in `eos.json`, so the settlement shows their codes.
- Checked on mock data: full web suite, tsc, lint, build, budget, pictures in both languages and widths. No real server.

**S4c, web part (claude-web, 2027-01-02, branch `task/T-0280-s4c-loan-policy-web`, on top of the S4c server branch and #1012).**
- Loans tab: picker of the legal entity when there is more than one choice, the first one chosen. Policy, types (switch, ways, default) and history of that entity. The page says what is
  its own and what is the company's, and goes back to the company's after a question. 1 to 25 wages; "no limit" stays for the company and for an entity that follows it.
- Decided here: the last choice of the picker is the company's own setting, for who reads it. Without it a company with several entities could not change its own values, names or types.
  One entity: no picker, the page changes the company's values, unless that entity has values of its own.
- Who manages some entities only sees those, without the other limits and without adding a type.
- q1019-3: the request form, for himself and for an employee, sends `employee_id` and offers what is on in the legal entity of that employee (`loanTypeChoice.test.tsx`). Without a
  `loan_count` no number is shown.
- Tests: `entityLoans.test.tsx` (STALE_VERSION, no answer, rights, unsaved choice, history, types). Mock data only, no real server.
- Review of #1016, done: B1 (the text about open differences speaks of the last calculation, because the server works the warning out only then), q1016-1 (the company's setting names
  every legal entity with its own, also one he may not change), q1016-2 (turning a type off or on, or changing it, for the company says that a legal entity with its own setting keeps
  it; the warning about the last type too), q1016-3 (picker off while a save runs), q1016-4 and -5 (one value made the entity's own with the company's number, and one value given
  back), q1016-7 (type off until an employee is chosen), q1016-8 (the list of entities is read again with the company's setting). q1016-6 stays as it is.

**S4a, full last wage (claude-backend, 2027-01-01, branch `task/T-0280-s4a-eos-full-wage`), no migration.**
- `backend/crates/eos/tests/last_wage/mod.rs`: 10,000 + 2,500 + 600 = 13,100 in award, leave balance and report; an allowance that ended the day before, ends on the day, starts the
  day after; a raise in the last month; a commission; Art. 77; a draft of before says WAGE_CHANGED, a confirmed settlement does not move.
- `eos_loans_db.rs`, `approval_rechecks_the_last_wage`: the approval of another wage goes back to DRAFT; the new wage equals the monthly wage of the payslip.
- Run on the Mac, green: the whole eos suite, payroll unit tests and `month_db`, permission matrix, static scan, lint of eos, payroll and api, contract check. Not run: the other
  payroll and isolation suites. The query for older settlements was tried on a throwaway database with made-up data.
  After #999 and #1003 were merged in, again: the settlement, exit case, loan and liability tests, lint and the contract check.
- Formulas (after #1004 and the branch of #1007): `an_amount_with_a_formula_counts_what_a_full_month_gives` (1,500 x 2 = 3,000 in award, leave balance, Art. 77 and report; by days;
  a pay group's own formula; never below the contract), `a_stopped_formula_stops_the_settlement`, and the wage equals the full wage of the payslip with a housing formula
  (`approval_rechecks_the_last_wage`).
  Green on the Mac after that: the whole eos and reports suites, lint of eos, payroll, reports, api and worker, static scan, contract check. Payroll tests and permission matrix
  not again.

**S3a, server part (claude-backend, 2027-01-01, branch `task/T-0280-s3a-formula-engine`, migration 0131, merges after the branch of 0130).** How it works:
`backend/crates/payroll/README.md`, "How a pay item is set, and formulas".

| Part | State |
|---|---|
| Engine (`payroll/src/formula`) | built: parts, 33 named refusals with text in both languages, exact numbers, lazy IF, AND and OR, sentence, circles |
| Setting per item for the company or a pay group, one version | built. Choosable today: the company's switch, IN_RUN, and FORMULA for an allowance of the list. Refused with NOT_OFFERED: a switch per pay group, other payment ways, formulas of additions and deductions |
| Read, save, variables, check without saving | built: getPayItemSetting, setPayItemSetting, listFormulaVariables, checkPayItemFormula |
| Calculation | built for allowances, with the rule and its values on the line. A formula that cannot be worked out pays nothing and stops the sending |

**Tests.** Local, PostgreSQL 17: the whole payroll crate ran once, 610 passed and 2 failed (the audit entry of a setting lost its scope, fixed; an older test compared whole run
rows and met the new column, adjusted). Afterwards those two files, the library tests, the two new files and the pay item tests passed; not the whole crate again. Clippy of the
payroll crate and fmt passed. The schemas of the payroll types were compared with the contract.
First CI run (94ab5bbd1): contract check, isolation suite, restore drill, lint, e2e and the whole payroll and api crates passed. Red for known reasons: the migration number gap (0130),
two tests of `reports_db` and one of `payments.test.tsx` that are red on main too since the new year, and the text of the new warning (`reports/issues/2027-01-01_warning-text-formula-stopped.md`,
claude-web). Red by a doubled row in the fixture of the db crate: corrected after that run, not run locally. No real server.

After the review of #999, with 757493c1e (main and 0130) merged, local: the whole payroll crate 624 passed and 1 failed (a new test asked for a right the api role
does not have; corrected, passed on its own). Clippy of payroll, fmt and the contract check against the server's document are clean. Web: 74 files of the payroll module, 1,463 tests
passed, typecheck and eslint clean. No real server.

Differs from ADR-0018: a formula names an item by its `code`, not by an id (claude-orch, 2027-01-01: accepted if a code never changes and never goes to another item after a
delete). State of that condition:
- **Never changes: held by the database** for api and worker: `GRANT UPDATE` of `payroll_allowances` (0129) does not name `code`; unique per company (`payroll_allowances_code`).
- **Never given to another item after a delete: held by the service since s3a-7.** A new allowance of the company gets a random code (64 bits), as `payroll_entry_names` has. A caller
  cannot bring a code back: one that no allowance has is refused (400 `code` UNKNOWN_CODE); no screen sends one. Ready codes stay reserved and cannot be deleted; codes that exist stay.
  The database itself keeps no list of used codes: the release before still makes codes from names until both api and worker are replaced.

**Review of #999 at aeaee2e52 (BLOCK), corrected:**

| Point | What |
|---|---|
| B1 | `VACATION_DAYS` and `DAYS_TYPE` are not offered any more (VARIABLE_NOT_ALLOWED): a run had no real value for them. Row s3a-8 |
| B2 | In a month worked in part, days and minutes taken off (absence, unpaid and sick leave, lateness, early leave, short hours, days by hand) cost no more of an allowance than a paid day of that month gives. Overtime and days added by hand keep the full wage (N1 of the re-check; ADR-0018, amendment 1, row 7). Also in corrections and in attendance differences taken later |
| Codes | s3a-7, above |
| q999-1 | The stop, the warning text and the contract say that in a run that was opened again only a change of the data helps |
| q999-2 | `WORKING_DAYS` is called "Days in service this month" |
| q999-4 | AND and OR are worked out from the left and no further than the answer is known |
| q999-5 | The sentence of a formula is built once per run |
| q999-6 | A result above the most an allowance may be: own problem ABOVE_MAXIMUM |
| N1, corrections | A correction that starts from what was paid adds days at the full wage of the payslip. After a standing correction of a run with formulas the full wage is taken only when nothing was reduced; otherwise WAGE_UNKNOWN: start from the data |
| q999-8 | The sentence in `item_rules.rs` no longer says that the days of a month never cost more than its wage; the repair for months of 31 days is planned in this card |
| q999-9 | One test each of a reduced part month: correction, attendance difference, sick-leave review |
| q999-7 | Database test with absence, unpaid leave, a joiner, a leaver and an amount that changes in the month |

Known and as before, with or without a formula: with "a day = a month / 30" and proration by calendar days, a day of a 31-day month costs 1/30 and gives 1/31.

**Deploy notes.** The formula editor stays off until api AND worker both run this release (q999-3): a worker of the release before calculates a run without the formulas.

Open rows of S3a:

| Row | For | What |
|---|---|---|
| s3a-1 | claude-web | Done 2027-01-01 for the allowances tab, see "S3, web part" below |
| s3a-2 | claude-backend | The approver does not see that a formula changed since the last run |
| s3a-3 | claude-backend | The printed payslip does not show the rule of a line |
| s3a-4 | claude-backend | The salary page shows the amount entered for an allowance, not what its formula gives |
| s3a-5 | done | Payment ways in S3f; the switch of an entered addition or deduction per pay group in S5, printed papers (s3e-3) |
| s3a-6 | done | Base and frame of attendance items: S3d; overtime: S3h |
| s3a-7 | done | Random codes, see above |
| s3a-8 | claude-backend | Real values for `VACATION_DAYS` and `DAYS_TYPE` in a run (days of leave in the month, leave that is paid ahead), then offer them: rules with leave days are wanted. Decide which leave types count, and how such a day goes with `WORKING_DAYS`, which counts it too |
| q999-8 | claude-backend | Months of 31 days: a day costs 1/30 of the wage and gives 1/31, so all days together cost more than the month pays (ADR-0018, amendment 1, row 7). Repair it with or without a formula |
| q999-3 | claude-backend, before the first customer | Rolling deploy: a real guard, not a note, so that no formula can be saved while an api or a worker of the release before still runs |
| q999-10 | done | `refusalOf` and `OTHER_START` know FORMULA_STOPPED: own text, and the offer to start from the payslip |

**S3b, server part (claude-backend, 2027-01-01, branch `task/T-0280-s3b-allowances-server`, on top of #1004).** One commit per step.

| Row | State |
|---|---|
| s3w-1, housing | built: `HOUSING` has a way of working out and a formula, for the company or a pay group; BASIC and OTHER stay CONTRACT_ITEM. Never less than the contract gives for the days (`raised_to` on the line). Which housing amount counts where: ADR-0018, amendment 2. No switch (`may_switch: false`; the company sends `enabled: true`). The web row and its mock (`formulaMock.ts`, CONTRACT_ITEM for every item of the contract) are still to open |
| s3w-6, names of a ready allowance | built: a new name is refused (400 `name_ar` NOT_ALLOWED), the names it has may be sent along; names a company changed before stay |
| s3a-8, `VACATION_DAYS` and `DAYS_TYPE` | built, decided by claude-orch: offered with the true values of an ordinary run, 0 and WORKING, and with a description in both languages (`description_ar`, `description_en`) that says annual leave taken in the month is in the working days. Names changed for the same reason. The real values come with T-0205 |
| s3w-5, ready allowances, stored formulas | built, no migration: five more ready ones (remote work, mobile, food, education, cost of living; OTHER exists). A company that has one of its own, by name or by an older code, keeps it and does not see the ready one. BASIC and HOUSING show the formula that says how the run pays them (`calculation: FORMULA`, `formula`), which a run never works out. BASIC stays closed for a change |
| q1007-1 (B1) and q1007-3, ADR-0018 | corrected: the end of service owes the full-month result (done with S4a); row for loans |
| q1007-2, names at the first use | built: the ready names are stored, through the employee's pay and a salary change |
| For S4a | `payroll::full_month::full_month_pay(tx, employees, on)`: housing and allowances of a full month, and the codes that cannot be worked out |

Rows of S3b:

| Row | For | What |
|---|---|---|
| s3b-1 | claude-web | Open the row of housing (formula, no switch) and show `raised_to` on the payslip line; `formulaMock.ts` refuses every item of the contract |
| s3b-2 | claude-web | Show the description of a variable. `VACATION_DAYS` is offered now: without its description people take it for leave taken this month. `DAYS_TYPE` has texts and is hidden by the field. **Done, #1008** |
| s3b-3 | claude-web | BASIC and HOUSING come with `calculation: FORMULA` and a formula when nobody stated one; `payItemHandlers.ts` and `formulaMock.ts` still have two ready allowances and no such formula. **Done, #1008** |
| s3b-4 | done | The trigger knows the ready names of all seven (0134, S3c) |

Checked, local: library, `formula_pay_db`, `item_settings_db`, `pay_items_db`, `pay_items_migration_db`, `corrections_db`, `calculation_settings_db`, clippy of payroll, fmt, contract check against the server's document. Not
the other payroll test files and not the web. No real server.

**S3f, variable pay, server (claude-backend, 2027-01-02, branch `task/T-0280-s3f-variable-pay`, on top of #1013).** Migration 0138.

| Part | State |
|---|---|
| Payment way | built: an addition is paid in the run, outside it, or both with a default; for the company or a pay group, the group's pair wins whole. Rule shared with the loan types (`loans::types::chosen_ways`). Start value: in the run, so no run changes |
| Entry | built: has its own way; without one it takes the default in force for the pay group of the run, also from a file. A way the item does not have: 409 `payment_way` PAYMENT_WAY_NOT_ALLOWED |
| Ready additions | built: eight more, with names and descriptions, the ready ones first. A company with an item of the same name keeps its own and is not offered the ready one |

How an addition OUTSIDE_RUN counts: **nowhere in an amount.** Not in the payslip, gross, net, bank file, cost of the run, reports, half-wage limit, corrections, nor in the wage of the
end of service. The insurance wage never had additions in it. It stands apart (`facts.outside_run`, `RunColumns.outside_run`, summary, Excel column and its note): "recorded, paid by hand".
So nobody is paid twice, and no report says that the run paid him. A run with only such entries for a person pays him the salary without them.

Small choices: a later change of the setting changes no entry and marks no run; another item or days on an entry whose way does not fit is refused, not changed in silence; days are always in
the run (the run prices them); a repeat with the same key compares the way only when it was sent.

Checks on 2027-01-02 (Mac), before the last merges (#1013 with main, #1014): payroll unit tests 272, loans 45, files 29; database suites `addition_ways_db` 6, `entry_import_db` 9,
`corrections_db` 18, `entry_history_db` 5, `item_settings_db` 8, `pay_items_db` 13, `pay_items_migration_db` 2, `payroll_db` 83, `run_table_server_db` 7, `summary_db` 3; SQL scan 7;
contract check, `cargo fmt` and clippy (payroll, loans, reports, discipline, files) clean. Left to CI: the other payroll suites, permission matrix, isolation, discipline, reports,
restore drill, and q1014-10 with the state after the merges. No real server; the bank file was not run with an entry outside the run (it reads the net amount only).

Checks on 2027-01-02 (Mac) at 9db7a1ead, after the rows of the review and the merges of #1013 and #1014 (branch as it was, without the newest main): payroll unit tests 276 (2 ignored), files 29;
`addition_ways_db` 7, `entry_import_db` 10, `item_settings_db` 8, `pay_items_db` 13, `pay_items_migration_db` 2, `payroll_db` 83, `run_table_server_db` 7, `summary_db` 3; clippy
(payroll, files, api) and the contract check clean. Left to CI: the same as above, and `corrections_db`, `entry_history_db`, loans and the SQL scan, which were not run again.

**Deploy note.** OUTSIDE_RUN and BOTH are saved only after the last api AND worker of the release before are gone: that one would pay such an entry with the salary.

| Row | For | What |
|---|---|---|
| s3f-1 | done (S3i) | Payment card on the form of an addition (`payment_way`, `default_payment_way`, offered ways from the answer); the choice in the entry dialog, from `GET /v1/payroll/entry-names?pay_group_id=`; what is outside the run on the run page and the payslip; column OUTSIDE_RUN; names of the codes `ADD_READY_…`; the mocks |
| s3f-2 | claude-backend | Expense claim and business trip as ready additions: they wait for the parts their amounts come from, and are not shown |
| s3f-3 | done in S5 | The printed payslip and the printed summary show amounts outside the run apart, outside every sum, as "on record, to be paid by hand" |
| s3f-4 | later | No record that an amount outside the run was handed over, for now: the amount alone is recorded |
| b1024-1 | done | Forms say of an addition outside the run that it is recorded and not in the net; also for several people, in the row, in the employee's file and when it is edited |
| q1024-1 | done | Saving the ways of a pay group states its own switch again (null: as the company) |
| q1024-2 | done | Ways unreadable while an entry changes its item: the form says that it keeps its own way |
| q1024-3 | done | The way is sent whenever it is known, also a single one |
| q1024-4 | done | Saved for several people: said that it is outside the run |
| q1024-5 | done | The next step after an import makes no promise about the salaries |
| q1017-1 | done | An addition of the company whose English name a ready one has too comes first: in the file, typed by hand and in the list of items. Also one that is off or joined, as with the Arabic name (a file saved before is known again). Only for the ready ones of S3f: the older types were always found first |
| q1017-2 | done | A code that somebody has outside the run is no item that nobody has |
| q1017-3 | done | `outside_run_left_out` in the columns and the summary: the part of `outside_run_total` / `outside_run` of the people the run leaves out. No warning for a court hold: the field says that these amounts are outside the run |
| q1017-4 | done | An ALREADY_SAVED row shows the way of the entry the run holds |
| q1017-5 | done in S5 | `outside_run_people` and `outside_run_total` in the facts of the approval request, sent when there are some; of everybody, also left-out people, so the total means the same as in the run |

**S3i, variable pay, web (claude-web, 2027-01-02, branch `task/T-0280-s3i-variable-pay-web`, on top of the S3e web branch, S3f (#1017) and the printed papers of S5 (#1023)).**

- One card for the ways something is paid, for loan types and additions (`WaysFields`). On an addition: for the company or a pay group, ways from the answer, one default.
- Where an addition is entered (run page, one or many people, a cell, the file of the employee) the way is asked only when the item has both, the default first. One way outside is said, not asked. A way the item lost meanwhile is refused at the choice, and the ways are read again. An entry keeps its way, also when the item lost it, and can be moved while the run is open.
- The Excel file of entries has no column for it: each row says the way it takes, and the sum says how much of it is outside.
- What is outside the run: a column of its own in the table (also in the file of the table), a line beside the figures of the run and of the report, a part under the net in the drawers and on the payslip page (also on paper, as the server's PDF of S5), a mark in every list of entries, and in the history. It is in no other figure, and nothing says that it was paid.
- Who approves the run sees it in the request itself (facts `outside_run_people`, `outside_run_total`), with or without the right to open the run; on the run page the sum also stays when the amounts of the table cannot be read (q1017-5). The server sends the two facts from #1023, so this part is merged after it.
- Of the sum outside the run, what belongs to people who are left out is said beside it: leaving out does not hold it back.
- The drawer of an item leaves out what is outside, and says when the person has the same item outside too.
- Nothing is said of insurance or end of service.

| Row | For | What |
|---|---|---|
| s3i-1 | claude-backend, small | `payment_way` of a name is found by its words only (`/entry-names`, 50 names of the company at most): a form that holds an older name asks once more with its words, and a renamed one may not be found; the form then says that the default applies. A read by code would close it |

**S3h, what overtime and a penalty are priced from, server (claude-backend, 2027-01-02, branch `task/T-0280-s3h-overtime-base`, on top of #1013).** Migration 0139. Step 3 of the S3d order and s3d-1.
- Both are rows of `/v1/payroll/attendance-items` (new field `kind`), base per company and pay group, no switch. Nothing stated: paid as before.
- Overtime: the base replaces the full wage in the hour; the premium of his policy on the basic hour stays. Never below the full-wage hour + 50 % of the basic hour, with a day of at most 8 hours; then the line says "raised to".
- Penalty: built in is the basic salary. Read when a violation is previewed or recorded, by the pay group and amounts of its day, never more than a day of the full wage. Recorded ones keep their amount. A base that cannot be worked out for him: the basic salary counts, warning PENALTY_BASE_NOT_WORKED_OUT.

| Row | Who | What |
|---|---|---|
| s3h-1 | lawyer | On which wage are the caps of penalties measured (one violation: 5 days' wage; one month: 5 days' wage)? Built: days of one violation are counted in days of the chosen base, the month is capped at 5 days of the BASIC salary (the strictest reading), so with the full wage as base a part may wait for the next month |
| s3h-2 | lawyer | Where the company divides the overtime hour by the contract's day (9.6 h), the built-in full wage pays less than with a day of 8 hours. Left as it was (T-0218); every other base has the floor of 8 hours |
| s3h-3 | done in S3j | Rows of overtime and of penalties on the tabs; `raised_to` on an overtime line; words for PENALTY_BASE_NOT_WORKED_OUT |

**S3i, the attendance sheet knows the pay group's switches, server (claude-backend, 2027-01-02, branch `task/T-0280-s3i-sheet-group-switches`, on top of #1020).** Migration 0140. Rows s3d-4, q1013-1, q1013-2, q1013-3.
- Sheet, board, differences and the preview of a short absence count minutes and missing punches by the company's policy with the pay group's over it. A confirmation keeps both, so a group's change reaches a confirmed month only when its sheet is opened again.
- A group may switch lateness, early leave and short hours on over the company.
- Months confirmed before 0140 are paid as before: no calculated or locked run changes. What a group switches on, a missing punch too, is not taken over such a sheet (q1021-3).
- Somebody moved to another pay group after the confirmation is paid by the switches of the confirmation: the confirmed sheet is the truth (claude-orch, q1021-1).

**S3l, gaps of the pay items, server (claude-backend, 2027-01-02, branch `task/T-0280-s3l-item-gaps-server`, on main 7fe10bbb7).** Rows s3k-1 to s3k-5. No migration: 0144 is free.
- Built. On the Mac: clippy and all tests of `payroll` green; the other crates and the contract check run in CI. Done: own description of the attendance items and of OTHER; ready deductions `DED_READY_PENALTY` and `DED_READY_ADJUSTMENT`; «كامل الراتب» as the one
  name of the full wage (variable, sentence, payslip PDF); own deductions called absence or social insurance with the warning `also_taken_by_system`; `pay_group_id` of the list with `pay_group_setting`; the pay
  group in `open_runs`.
- **Deploy note (q1035-6).** No entry with `DED_READY_PENALTY` or `DED_READY_ADJUSTMENT` before the last api AND worker of the release before are gone: that one does not know the two codes.
- Approved on reading at b889d5f64. Rows, all built and tested:

| Row | State |
|---|---|
| q1035-1 | The contract says that the system MAY take it too. Web words: claude-web |
| q1035-2 | An own item with the name of a system line has «(يدوي)» / "(manual)" on the payslip, the run and the file. Written when the run is calculated, so a locked month stays as it is. The entry itself keeps the plain name |
| q1035-3 | Both texts of the manual adjustment name the type for an amount overpaid in an earlier month |
| q1035-4 | Runs and their pay groups in one query; a run deleted meanwhile is skipped |
| q1035-5 | «حسم جزائي» can be renamed to «خصم جزائي» |
| q1035-6 | The deploy note above |
| q1035-7 | Tests: `absence_and_insurance_by_hand_stay_apart_from_the_ones_of_the_system` (limit, GOSI column and total, correction) in payroll_db, `a_file_with_absence_and_an_own_penalty` in entry_import_db |
| q1035-8 | The company's own deduction with the name of the ready penalty, with either word, answers `also_taken_by_system` too. Branch `task/T-0280-s3l-own-penalty-warning`, not built yet |
| s3l-1, later | The ready names «بدل هاتف» and «بدل تعليم» (claude-orch's decision) go with the next migration that touches ready allowance names: new names in `READY_ALLOWANCES` and in the function of 0134, rows that have exactly the old ready names take the new ones. The old ones are still found: the comparison drops the article |
| s3l-2 | Checked with #1023: offer, typed name, file and `pay_group_setting` read the group's row first and the company's switch second. The calculation pays every entry of the run and reads no switch of an entered item: nothing that stands in an open run can be switched off where the switch reaches it. Test: `the_group_wins_over_the_company_both_ways`, now with the list and a ready deduction |

- Open: a penalty typed by hand passes no limit of the discipline rules (only the limit on all deductions). The expense claim and the business trip wait for their parts.

**Deploy notes (S3h, S3i).** Until the last api AND worker of the release before are gone: no pay group switched ON for lateness, early leave, short hours or a missing punch, and no base for overtime or penalties. Before the first switch of a pay group: open months whose sheet was confirmed before 0140 are reopened and confirmed again. Such a sheet kept nothing of the groups: what a group switches on is not taken over it, but what a group switches off already counts (q1028-1).

| Row | For | What |
|---|---|---|
| s3i-1 | done in S3j, but for one field | Sentences on confirmed months and `has_effect`. `ItemBase.problem`: nothing in the web shows it yet |
| q1021-1 | claude-backend, then claude-web | Warning on the run: "moved to another pay group after the attendance sheet was confirmed; reopen the sheet to apply the group's rules". Not small: the version does not keep the group, so it needs the time of the move, a new warning code in the contract, and its words in both languages |

**S3n, the editor of the whole overtime formula, server (claude-backend, 2027-01-02, branch `task/T-0280-s3n-overtime-editor-server`).** Source of every row: the private build sheet and the form it names. **The list of variables is ours**, taken from the variables of the stored formula; the list on the screen itself was not seen (claude-orch asks claude-jisr).

| Option | Effect on the pay | State |
|---|---|---|
| Company switch | Off at the start: only the base can be edited and nothing changes. On: the whole formula can be written. Switched off again: a written formula stays in force and is shown, and can only be replaced by a base | new, setting `payroll.overtime_whole_formula`; decided by claude-orch. The answer says both: `whole_formula`, `may_write_formula` |
| Whole formula, for the company or a pay group (the group wins) | Replaces base and frame. Saved unchanged it pays to the halala what it paid | new; scopes there |
| Variables | Full wage, basic salary, days of the month (30 for overtime, as now), hours of a day, rate of his overtime policy, hours worked | new list, same values as in the frame |
| Salary items | Each allowance in use, its amount of a full month or the result of its formula; 0 for who does not have it | engine there, new for the whole formula |
| `+ − × ÷ ( )`, numbers, comma inside a function | as in the base | there |
| IF NOT AND OR ROUND ROUNDDOWN ROUNDUP FLOOR CEIL ABS MIN MAX MOD SQRT, TRUE, FALSE | as in ADR-0018, amendment 1; IF works out only its branch | engine there |
| Comparison signs | Not in the source form. The server takes them, because IF needs a condition; whether our page offers them is for claude-web | there |
| Refusals at saving (empty, operators, brackets, zero, unknown variable) | Not saved, with the place of each problem | there; "not for this item" new |
| The final formula in words | none | there |
| Calculated by | One choice, a formula: no effect | there |
| Description | none | #1035 |
| Link to the overtime policy | Gives the rate | there |
| Payment way: in the run, by hand, both, and the default | By hand: outside net pay and bank file. Only "in the run" was seen for overtime; the form offers all three | **missing**, in the base form too: next slice, s3n-1 |
| Legal floor | Every result below it is raised to it and the line says so | there, unchanged |

- Server: contract, `item_base::written`, `calc::overtime_by`, the two levels, kept with the run (`item_rules`) and with the rates of the month. No migration: 0144 stays free.
- A later difference asks the formula for all hours of that month, the typed ones too; where it does not work out before or after, the difference is not priced (as for a base). A correction with hours it cannot work out is refused, FORMULA_STOPPED.
- The printed payslip shows the words of the formula, its values and the amount.

| Row | Who | What |
|---|---|---|
| s3n-1 | claude-backend, next slice | Payment way of overtime: in the run (start value, so nobody's pay changes), by hand, both, and the default. Its table first: net pay, bank file, later differences, corrections, and what the payslip says about overtime paid by hand |
| s3n-2 | claude-web | The setting on the settings page; the editor with functions; `whole_formula` in the form while the setting is off; an overtime line with `overtime.whole_formula` shows `formula`, not the steps of the hour |

**Deploy note (S3n).** The setting stays off until the last api AND worker of the release before are gone: that one cannot read a whole formula and its runs would fail.

**Steps for the release list (S3n).** Nothing in the program enforces the deploy note (q1039-1), so it is a step of the release: 1. replace every api and worker, 2. see that none of the release before runs, 3. only then set `payroll.overtime_whole_formula` on for anybody.

**After the review of #1039.** q1039-2: while a whole formula stands, a change of OVERTIME always says `formula` (null takes it back); left out it is refused, `formula` REQUIRED, so a page that does not know of whole formulas removes none. q1039-3: the contract says that `hour_amount` of a whole formula is an average.

**S3o, payment way of overtime, server (claude-backend, 2027-01-02, branch `task/T-0280-s3o-overtime-way-server`, on top of #1039).** Migration 0146. Row s3n-1. In the run stays the start value, so nobody's pay changes. Source: the private build sheet; only "in the run" was ever seen for overtime, so what "by hand" does below is ours.

| What | In the run (today) | By hand |
|---|---|---|
| Which hours | all | an entry keeps the way it was saved with; hours of the attendance sheet take the default of the pay group when the run is calculated |
| Amount | formula, floor | the same: what all hours of the month pay, less what those in the run pay |
| Net pay, run total, reports | counted | not counted; shown with the amounts outside the run, with hours and amount |
| Bank file | in the salary | not in it |
| Half of the wage due (the most that is deducted) | overtime raises it | it does not, so a loan can take less that month |
| Social insurance, end of service, leave pay | **overtime is in none of them today** (insurance: basic and housing; the other two: the wage of a full month) | the same: nothing is taken out |
| Later differences | in the line of that month | the overtime part goes by hand too, below zero when he got too much; days and minutes stay in the salary |
| Corrections | typed or calculated again | only the salary part is corrected; what is by hand stays as recorded. Typing hours where all overtime was by hand is refused |
| Payslip | line OVERTIME | in the part "on record, to be paid by hand", never as paid |
| Default changed after the calculation | – | works at the next calculation; a sent or locked run keeps its own |

| Row | Who | What |
|---|---|---|
| s3o-1 | lawyer (open list of claude-orch) | Overtime is wage: may it be paid outside the bank transfer? |
| s3o-2 | claude-web | Payment way in the overtime form (left out it stays as it is, null takes it back; while a whole formula stands `formula` is always sent); the way on an overtime entry; hours beside an amount outside the run; in a correction `overtime_by_hand` (only hours paid with the salary are typed) and `overtime_by_hand_changed` |
| s3o-9 | claude-backend, done on `task/T-0280-s3o9-overtime-ways-server` | Who has rights in one pay group only could not read how overtime is paid. `GET /v1/payroll/entry-names` now answers it in `overtime_ways` for the pay group asked for, with either `kind`. Web: read it there and offer the choice |
| q1047-7 | claude-backend, done on the same branch | A later difference of overtime by hand can be below zero: he was paid too much by hand and nothing takes it back by itself. README and a test: listed as NOTHING_TO_PAY, in no sum, not recordable. The sentence on the page: claude-web |
| s3m4-1 | claude-backend, done on the same branch | An overtime difference below zero was taken off the total to pay by hand: 300.00 due and 50.00 too much read 250.00, though nothing takes the 50.00 back. Now two figures that are never set off: `outside_run_total` (only above zero) and `outside_run_excess` (too much, without sign), in the run's columns, rows, items, the summary, both PDFs and the Excel table. The approver reads the second apart when it is above zero (`outside_run_excess_people`, `outside_run_excess`); requests sent before keep their figure. Web: claude-web |

**After the review of #1042 (2027-01-02).**

| Row | What was done |
|---|---|
| B1 | What is paid by hand counts as pay when a run is compared before sending and locking: another amount or other hours refuse the lock, PAY_CHANGED. On main nothing could reach the gap with an addition (entries cannot change once the run is sent); the fix covers it, with a test |
| B1, sending | A later difference that is only overtime by hand is shown in the attendance of the run and in the list of open differences (`by_hand`) and is part of the mark of what may be paid twice. He gets no notice: it would say that it is in his salary |
| q1042-1 | Test: calculated, sent and locked through the queue as `app_worker` |
| q1042-2 | Left out, the payment way stays as it is |
| q1042-3, q1042-4 | The preview of a correction shows the hours and amount by hand, and says when the data of today gives another one; the correction does not settle it |
| q1042-5 | The open difference shows the part by hand |
| q1042-6 | The summary shows the rows by hand also when they add up to nothing |
| q1042-7 | The amount by hand keeps its formula and `raised_to` |
| q1042-8 | Below zero the papers say: more on record by hand than is due |

**Deploy note and step for the release list (S3o, q1042-9).** No overtime is set to "by hand" or "both" before every api AND worker of the release before is gone. That one pays such an entry with the salary, and its calculation leaves `payroll_runs.sheet_overtime_way` as it was. Steps: 1. replace all, 2. see that none of the release before runs, 3. only then set it. Nothing in the program enforces it.

**S3b, web part (claude-web, 2027-01-01, branch `task/T-0280-s3b-allowances-web`, on top of #1007).**

- Housing opens the same form: way of working out, formula, company or pay group. Names read only, no description field (the server keeps none for an item of the contract), no switch.
- The form says that never less than the contract's housing is paid and that social insurance counts the contract's amount. It says nothing of the end of service: that changes with S4a.
- `raised_to` is said under the line: drawer of the amount, drawer of the person, payslip page.
- After a change the page says that calculated runs need a new calculation, without naming months: the list sends no open runs for an item of the contract.
- The mock follows the server: BASIC and OTHER refused, HOUSING allowed, never below the contract.

- Second round, same PR: the form of an allowance, new or not, is a page (`&item=new` or `&item=<code>` after `?tab=allowances`) with a path, a way back and the cards "details" and "value"; additions and deductions keep their dialog, and so do the switch and the delete question. Typed text is asked about before a link or Back loses it; "cancel" leaves at once. Wording of values, states and the two card lines follows the reference, but the first line keeps what the law says of the insurance wage and does not name the end of service.

Rows for the server (names and defaults come from it; the web shows what it sends):

| Row | What | Where |
|---|---|---|
| s3w-7 | TRANSPORT is «بدل مواصلات» / "Transportation". The old names stay known, or «بدل النقل» typed by a company becomes another allowance | `components.rs` `READY_ALLOWANCES`, `payslip_pdf.rs` labels (also printed on payslips) |
| s3w-8 | HOUSING is «بدل سكن» / "Housing", BASIC in English "Basic Salary" | `payslip_pdf.rs` labels (also printed on payslips) |
| s3w-9 | Commission is off for a new company. Today the server has it on, like the mock: `pay_items.rs` `blank()` gives `stopped_at: None` to a ready allowance without a row. Companies that pay it must keep it on | `pay_items.rs`, `item_settings.rs` |
| s3w-10 | A description for housing that the company can change, and a ready description for each ready allowance | `pay_items.rs` |
| s3w-11 | Order of the first card: basic, transport, housing, commission | `pay_items.rs` |
| s3w-12 | A loan paid out in the run (`LOAN_PAYOUT`) is not a cost: it is money that comes back. Today it is an addition and so part of `cost` and `net_plus_employer`, of the run, of each row and of `previous`. Leave it out of both and send its sum apart (e.g. `loan_payouts` in `RunGroupTotals`), also of the last run; `net`, `gross` and `additions` stay. The PDF and the Excel file use the same sum. To decide with it: the deductions of the cost also hold loan installments, so money that comes back makes the cost of its month smaller. After that the web says under the cost «سلف تُصرف مع الراتب: 3,000.00، ليست من التكلفة» / "Loans paid with the salary: 3,000.00, not a cost" in the figures and the report, with a test that earnings + additions − deductions is still the net | `columns.rs` `net_plus_employer()`, `summary.rs`, `summary_pdf.rs` |
| q1008-8 | claude-web: a setting save without an answer, then Cancel: the list must say that we do not know whether the formula was saved | `useItemForm.sayHalf` |
| q1008-9 | claude-web: bring back the built-in housing formula (`calculation: null`), or say that fixed value pays the same | `ItemValueFields.tsx` |

(These numbers are of this table; the table of S3a below has a s3w-7 of its own.)

- Third round, same PR: the blocker and the rows of the review (`reports/reviews/PR-1008_T-0280-s3b-web_review.md`), `task/T-0280-s3b-allowances-server` merged, s3b-2 and s3b-3. The formula every company has for housing is shown with what its words mean; "remove it and write another" empties it, as the field has only the four signs and brackets. `DAYS_TYPE` is explained under that formula and is still not in the list.

**Merge order: only after S4a** (end of service counts the housing formula), or the award would be too low. Open: descriptions of variables and more ready allowances, when the contract has them.
Checked against the mock only, no real server.

**S3c, names of the ready allowances, server (claude-backend, 2027-01-01, branch `task/T-0280-s3c-ready-allowance-names`, on top of #1007).** Migration 0134.

| Row | State |
|---|---|
| s3w-7 | built: transport is «بدل مواصلات» / "Transportation". The old name stays known, so typing it makes no second allowance. A company's own name stays |
| s3w-8 | built: housing «بدل سكن» / "Housing", basic "Basic Salary". A payslip calculated before prints the old names (`facts.words` below 2) |
| s3w-9 | built: commission is off for a company that starts now; every company that exists got a row, switched on |
| s3w-10 | built: housing takes a description (updatePayItem, nothing else of it); `ready_description_ar` / `_en` for the ready allowances and housing |
| s3w-11 | built: basic, transport, housing, commission, then the rest |
| s3c-1, claude-web | Show `ready_description_*` while `description` is null; open the description of housing (its `version` is the one of its setting, so read both again after a save); the web has its own words for BASIC, HOUSING and TRANSPORT in `payroll:line.*`, and a payslip on the screen with `facts.words` below 2 keeps the old ones; the mocks. **Built 2027-01-02, branch `task/T-0280-s3c-web`** |
| s3c-2, claude-backend, later | The employee summary (`reports/src/person_summary.rs`) and the letters have their own words for basic and housing |
| q1009-1, deploy | 0134 locks `payroll_item_settings` and then `payroll_allowances`, the app the other way round: run it at a quiet time; a deadlock rolls the migration back whole, run it again |
| q1009-2 | done in S5, server | `/columns`, `/summary`, the report rows and the lines of a correction send the names of that month's payslips (`facts.words`). The web can take the names of the server before its own |
| q1009-3, claude-web, with s3c-1 | Say clearly that commission is off and where to switch it on when NAME_STOPPED comes back. **Built with s3c-1**, in the form of a monthly allowance, for every allowance that is off |
| q1009-4, q1009-5, small | The name comparison in SQL folds fewer characters than `allowance_key`; a company that deletes its own «عمولة» finds the ready one off |

**S3c, web part (claude-web, 2027-01-02, branch `task/T-0280-s3c-web`, goes into #1009).**

- The payslip page keeps the three old names while `facts.words` is below 2, and a name that was frozen on the payslip comes first, as in its PDF. The drawers of a run take today's names, as its columns do (q1009-2); so do the correction pages.
- Housing has one version for its description and its setting: after the description is saved the form reads the setting again, and a change of the other part by somebody else is still seen.
- The mock is a company that starts now: commission off, new order, old names still known.
- Checked on mock data: full web suite, tsc, lint, build, budget. No pictures, no real server.

**S3d, deductions that attendance works out, server (claude-backend, 2027-01-02, branch `task/T-0280-s3d-deductions-server`, on top of #1009).** Migration 0135. T-0251 S2.

| Step | State |
|---|---|
| 1, base | built: unpaid leave, sick days, absence, lateness, early leave, short hours, missing punch. The company or a pay group writes the base; the frame belongs to the program, is stored with it and shown. Built in: the full wage, so nobody's pay changes. No line takes more than the same days or minutes at the full wage; if the base gives more, it is lowered and the line says so (`formula.lowered_to`) |
| 2, switches | built: absence for the company and a group; lateness, early leave, short hours and missing punch for a group over the company settings. Unpaid leave and sick days are locked on. Off: what was found stays on sheet and payslip |
| 2, missing punch | built: one day per case that somebody settled as NOT_WORKED on the attendance sheet, with a reason; open or kept cases cost nothing; the minutes of such a day are not taken as well |
| Kept | a run that was sent or ever locked keeps bases and switches; corrections and attendance differences price with those of the payslip |
| 3, overtime | not started |

**Deploy notes.** No base, switch, NOT_WORKED answer or `DAY_RATE` is saved before api AND worker both run this release (as q999-3). The release before ignores bases and switches, and cannot read a sheet with NOT_WORKED or DAY_RATE.

| Row | For | What |
|---|---|---|
| s3d-1 | done | Penalties: claude-orch decided 2027-01-02: a base per company and pay group, start value BASIC, no switch. Built in S3h |
| s3d-2 | done (S3e) | Deductions tab on `/v1/payroll/attendance-items`; `payroll.missing_punch_deduction` takes DAY_RATE; the answer NOT_WORKED on the month sheet (reason required); words for the line MISSING_PUNCH and the unpaid reason MISSING_PUNCH (`payrollTypes.ts`, `payrollModel.ts`, `lineSource.ts`, `run/allItems.ts`); mocks |
| s3d-3 | claude-backend | The board offers no NOT_WORKED action: its APPLY asks for no reason. It shows the case as APPLIED, and UNDO works |
| s3d-4 | done | The sheet reads the group's switches, and a group may switch minutes on. Built in S3i |
| q1013-1 | done | The opposite case and a missing punch of a group on sheet, board and preview. Built in S3i |
| q1013-2 | done | `has_effect` in the answer. Built in S3i |
| q1013-3 | done | `ItemBase.problem`; a later difference of it is not priced. Built in S3i |
| s3d-5 | claude-backend | Early leave, short hours and a missing punch are never taken from live attendance |

**S3e, web of the attendance deductions (claude-web, 2027-01-02, branch `task/T-0280-s3e-deductions-web`, on top of #1011 and #1013).** The deductions tab asks for a pay group; each item that attendance works out has a form with what it is priced from and, for a group, its switch. A missing punch is settled as not worked on the month sheet.

| # | Who | What |
|---|---|---|
| s3e-1 | done in S3j (web) | Overtime: what it is priced from, for the company and per pay group; the group picker is on the additions tab |
| s3e-2 | done (S3f, S3i) | Payment card of additions, and the ready additions that are missing (q1011-7) |
| s3e-3 | claude-backend, then claude-web | Switch of an entered addition or deduction per pay group (s3a-5); until then its list says that it is the same for every group |
| s3e-4 | done in S3j | The penalties row has its formula and its form; it starts at the basic salary, and a penalty that is recorded keeps its amount |
| q1015-1 to -5 | done (S3e) | The form of a pay group says what its switch or a new base does before it is saved; a lost answer keeps the choice and blames nobody; a deleted or stopped group in the address is said and cleaned; nothing about all groups while they load; a refused stored base leads to the form |
| q1013 B1, web | done (S3e) | Lateness, early leave and short hours of a pay group offer "as the company" and "off" by `may_switch_on`, with the reason; in the list "on" means to follow the company again, and there is nothing to press while the company does not take them |
| q1015 B1 (second) | done (S3e) | A month confirmed under another rule of the company than that of today: the switch of a group no longer says that nobody's pay changes, and "as the company" says which rule such a month takes. Changes again with s3i (a confirmed month keeps what the group stated too) |
| q1011-1 to -6 | done (S3e) | Form address without `tab`; no formula reads for entered items; the formula word only where it can be changed; switch of missing punch and absence; link to how an hour is counted; who can change the policy |

**S3, web part, allowances tab (claude-web, 2027-01-01, branch `task/T-0280-s3-formula-editor-web`, on top of #999).**
Code: `web/src/modules/payroll/formula/` (the field for all tabs, the rules, what a line and a stop say) and `paySettings/items/itemValue.ts`, `ItemValueFields.tsx`.

| Part | State |
|---|---|
| Formula field | built: chips with a cursor between them, typing of digits (Arabic digits too) and signs, Enter, leaving the field, Backspace, Delete, arrows, Home and End, pressing with the pointer, two lists with search, clear at once, the sentence (folded from 200 characters), red lines and the marked chip |
| Rules | the same steps and codes as `formula::read`; what only the server can see (circles, conditions in a stored formula) comes from the check route, and a refusal at saving stands at the same place |
| Names | variables and items come from the server only. No code is ever shown: a word without a name reads "variable not available" |
| Form of an allowance | English name, then Arabic, both required for a new one, with examples; the way of working out must be chosen; the formula field only for a custom formula. A new one is saved in two steps (item, then setting); when only the first was saved the form says so and goes on |
| Company or pay group | picker in the edit form, only when the company made own groups. A group can follow the company, whose formula is then shown. What was typed for one scope stays while another is looked at |
| List | the column shows fixed amount or custom formula, of the company |
| Switch and delete | IN_FORMULA names the allowances whose formula uses it |
| Run | the rule and its values under the line in the drawer of an amount, the drawer of a person and the payslip page; FORMULA_STOPPED with the reason of each allowance there and among those who stop the sending, with a link to the allowances |

Review of #1003 at 61001cdc4 (BLOCK): B1 (Arabic names in an English sentence turned the signs around), B2 (a retry after a lost answer took back what somebody else saved for the
company) and q1003-1 to q1003-7 are fixed in local commits. New with q1003-1: the 0.00 of a stopped allowance in the run table opens its reason.
After these fixes the whole web suite ran again: 4545 passed, 1 failed (the same `payments.test.tsx` case). Type check, lint, i18n tests, build and bundle budget passed.

Re-check at 1a8d23dfd: B3 (the card "fixed" no longer says it enters the end-of-service award; the wage protection file does take every earning, `wps.rs:280-282`) and B4 (a stored
formula this page only shows is always the one of now after a stale save, with a test) are fixed in a local commit. Filed for claude-backend, P1:
`reports/issues/2027-01-01_eos-wage-leaves-out-company-allowances.md`.

Missing on the page, and why:

| Row | For | What and why |
|---|---|---|
| s3w-1 | done | Housing has a pencil for its way of working out and its formula (server: #1007). It has no switch, on purpose |
| s3w-2 | claude-backend | The list of items carries the way of the company only, so it cannot say that a pay group differs |
| s3w-3 | claude-backend | A new allowance has no words of its own before it is saved; the web reads those of another allowance. A route without an item, or a formula in the create route, would make it one step |
| s3w-4 | claude-web, later slice | Decided by claude-orch 2027-01-01: this field keeps + - * / ( ); functions and conditions belong to the editor of a whole expression. A stored formula with them is shown read only as its sentence |
| s3w-5 | claude-backend | Ready allowances that are still missing (six); stored formulas of the salary and of housing |
| s3w-6 | claude-backend | Decided by claude-orch 2027-01-01: both names of a ready allowance are locked, the description stays open, names a company already changed stay. Done in the web; updatePayItem still takes a new name and must refuse it as for ready additions and deductions (`name_ar` NOT_ALLOWED) |
| s3a-6 | done (S3e) | Base of attendance items: the server offers it since S3d, see s3d-2 |
| q1003-8 | done | In a reopened run the stop says that the approved formula stays and only the data of the person help; the link to the formulas is not shown there |
| s3w-7 | claude-web | The other tabs use the field when the server offers a formula there. A payment way is not asked: only one is offered |

**Tests.** The whole web suite: 4537 passed, 1 failed (`payments.test.tsx`, "cash needs the reason…": red on main since the new year, corrected in #997, not in this branch). After one
later fix in `itemValue.ts` only the tests of `paySettings` and `formula` ran again: all passed. Type check, lint, i18n tests, build and bundle budget passed. Against the mock only, no real server.
Pictures (both languages, phone width) are with claude-orch, not in this repo.

**S5, the table of the run page, web part 1 (claude-web, 2027-01-02, branch `task/T-0280-s5-run-table-web`, on main).** No server change, no amount is worked out in the web.

| # | What | State |
|---|---|---|
| W1 | Each tab counts what the search and the filters leave of it; whoever is not paid stands last when sorted by anything but the name; an empty tab says why | built |
| D2 | Whoever the run does not pay has a dash for every amount, his days and the difference; what was entered after the calculation is still shown; his calculated pay stays in his drawer and in the totals | built |
| W3 | Each percentage says the amount and month it is counted from; "—%" where there is none; more than 13 pieces fold | built |
| W5 | Signs on the monthly allowances, totals, overtime and insurance; brackets of a long name on their own line; columns of entered amounts are marked | built |
| W4 | Search in the two long parts of the customise drawer; the button counts the choices that differ from the standard table | built |
| q1025-1 to -7 | The last row says when it holds amounts of left-out people, and is of those found once the search or a filter hides anybody; what a formula gives has only its own sentence; absence and unpaid leave do not lower an allowance; a calculated net below zero stands in the drawer of whoever is not paid; "no earlier locked run" | built |
| W2 | The tab, the filters and the order stand in the address; the tab and the filters come back at the next visit, per person and company, and are cleared at sign-out. What is searched for stays with this page alone, never in the address or the storage. A clear button beside the filters. New filter: employment type | built |
| W10 | Previous and next person in every drawer of one person, in the order of the table; whoever is left out is passed by, except in his own tab | built |
| W7 | The days, insurance, payment and company cost cells open a drawer of that part; a cell of 0.00 does not open yet | built |
| B1, q1033-1 to -5 | The change from last month belongs to the person on screen, and somebody without a payslip then has nothing to compare with; the cell drawers say when the run does not pay him; the remembered order stands in the address from the start; the way back after a session that ended or into another company has none of it; a second tab brings nothing back after the sign-out; tests for each | built |
| W8 | Whoever joined in the month of the run is marked as new beside his name | built |
| W11 | The payslip opens beside the table: both sides, net, payment, PDF, previous and next; a preview until the run is approved | built |
| W9 | Coming back to the page reads the run once more; when somebody changed it meanwhile the page says so and offers to refresh; closed = not said again for that change | built |
| W13 | A left-out person can be moved to another pay group from the month after the run on, for who manages runs of the whole company | built |
| 0.00 | Cells of 0.00 open in the new table. The left and right arrow keys reach them, the Tab key passes them by; previous and next go through everybody in the order of the table | built |
| Next | Notes (W12), prints, bank filter and the filter of the figures after the server part. The chosen columns stay out of the address on purpose | open |

**S5, run table, server part (claude-backend, 2027-01-02, branch `task/T-0280-s5-run-table-server`, on #1019 and S3d, migration 0141).**

| Part | State |
|---|---|
| Notes | read by who reads the run, written by who edits its amounts while the run is open; count per person in `/columns`; never on a payslip, a notice or in the audit log |
| Bank | `with_bank` of the payslip list: code and name, no number; only with the company-wide right on employee files |
| Summary of some people | filters of department, work place, job title, nationality, payment, employment kind; the month before is filtered alike; 403 with a filter for somebody who is only a party to the approval |
| Names of the month | q1009-2, see its row |

| Row | For | What |
|---|---|---|
| s5-1 | done | 0141 is signed (claude-db, review of #1022, sha256 in AREA.md) |
| s5-2 | claude-security | Read the bank field (shown by the rule of the masked number, not audited) and the 403 of the filtered summary |
| s5-3 | known | The filters read the record of today, as the table does: in an old month somebody counts in the department he is in now |
| q1022-1 | done | Nobody reads, writes, changes or deletes the notes on himself (403 `employee_id` OWN_PAYSLIP); his own row in the table says 0 notes |
| q1022-2 | done | The audit row of a deleted run says how many notes went with it |
| q1027-1 (T-0289) | done | December is locked on the 25th: a case that began before today is not ended inside the rest of it (409 PAYROLL_LOCKED), only with its last day or later. Kept as it was, on purpose: a NEW case from today on in a locked month is accepted, and so is changing or deleting one that begins today or later; the run already paid does not see it |
| q1019-4 | claude-backend, later | "Not in your scope" and "unknown" as one answer: `require_on_employee` stands in about seven crates with over 80 callers and documents its order, so it is a slice of its own |


**S5, printed papers, and the switch per pay group (claude-backend, 2027-01-02, branch `task/T-0280-s5-run-print-server`, on the run table server and S3f).** No migration.

| Part | State |
|---|---|
| s3f-3 | payslip PDF: a box under the net; summary PDF: a section after the items, with the part of left-out people. Nothing is added to the net or to "amount paid out", and no word says that it was paid |
| q1017-5 | see its row; `outside_run_items` in the summary answer is new (the PDF needs the items) |
| PDF of the table | `POST …/table/pdf`, same body, rights, refusals and audit as the Excel file. A4 landscape, right to left in Arabic, headings on every page; further columns in further parts with the employee and the total again |
| Notes as files | `GET …/notes/xlsx` and `…/notes/pdf`: number, name, note, writer, time, last change |
| s3a-5, s3e-3 | a pay group switches an entered addition or deduction on or off over the company, or follows it. Offered names, typed names, codes and the file follow. 409 `stopped` IN_OPEN_RUN while an open run that the switch reaches has an amount |

Small choices: the files of the table and of the notes need the right to see the run, as the Excel file of the table always did (not the right of the bank file); the company's switch no longer looks at
open runs of groups that state their own; an allowance has no switch per group, because it stands on the salaries of people.
Fixed on the way: the Excel file of the table failed for more than about 1,600 people, because its audit entry was longer than an audit value may be; the ids go into rows of 500 now.

Checks (2027-01-02, Mac, with #1022, #1026, #1027 and main merged): format and clippy of the workspace; unit tests of payroll (287) and files (29);
`addition_ways` 7, `entry_import` 10, `entry_switches` 2, `item_settings` 8, `run_notes` 6. The long payroll suites and the permission matrix follow.
Found by the new test and repaired: the switch of a pay group also moved the switch of the company.

| Row | For | What |
|---|---|---|
| s5p-1 | claude-web | Table menu: PDF beside Excel; notes: PDF and Excel; refusals TOO_MANY_TO_PRINT, TOO_MANY, BUSY; the group's switch in the forms of additions and deductions (`may_switch` says it) |
| q1022-1, files | done | The Excel and PDF of the notes leave out the notes on the person who downloads. The file says so to everybody with an employee record, whether there are any or not, so the sentence gives nothing away |
| q1023-1 | done | The setting of an addition or a deduction for a pay group says `enabled`: true, false, or null to follow the company. Left out: 400 `enabled` REQUIRED, and the switch stays |
| q1023-2 | done | A note written or changed by a user without an employee record says so in the files, in the cell of the writer |

**S6, group settings, web part (claude-web, 2027-01-02, branch `task/T-0280-s6-group-settings-web`).** Pictures are with claude-orch, not in this repo.

| Row | State |
|---|---|
| W1, create page | built: pay day and attendance in the first step for who has `payroll.component.manage`, saved with the group's settings right after the group is made; not saved = a warning with the link, and the next step goes on. Third step with the approval and the managers of the group page, for who may choose either; something unsaved is asked about before it is left |
| W2, attendance policies | built: two tabs, each by its right; `?focus=` still opens the setting. Second tab: who is exempt now or later, search, department, place; several added with one period and reason; one or several taken out after a question, from today on (the rule ends yesterday, earlier days stay). Each refusal names the person. The page says that no overtime is counted either |
| W3, people of a group | built: open the file, edit the salary, each by its right. With an open run of the month the drawer of the run opens, else the pay in his file |
| W4, links that carry the group | built for the deductions, the one page that reads `?group=` |

Not built here, each with its own card: T-0284 exemption from deductions alone (first), T-0285 hour rate policies, T-0286 day basis, T-0287 part months, T-0288 cut-off day, T-0289 bug: an
exemption from before a locked month cannot be ended. A case that also holds reduced Ramadan hours is changed on the page of special cases. Currency per group is not proposed.
**S6b, settings of a pay group against the code (claude-backend, 2027-01-02, branch `task/T-0280-s6b-group-settings-server`, on #1035), no migration.**
Read for the answers: the build sheet, the notes, the captured answers and scripts (private). "Pay" = it changes what somebody is paid.

| Part | Option | State | Pay |
|---|---|---|---|
| List | Cards with people and currency, only the groups the reader may set up, states, create | built | |
| Data | Name | built, both languages, unique in the legal entity (400 / 409) | |
| Data | Pay day | built (1 to 31 or none). Leaving the cut-off day out comes with T-0288 | |
| Data | Cut-off day; the window of one month changed by hand | missing, server and web: T-0288. The second half is new, it is not in that card's text yet | yes |
| Data | Currency | one for the company; per group missing, server and web, not proposed | yes |
| Data | Attendance switch | built, with the source and the company's value | |
| Data | Payslip: shared, days after, e-mail | built | |
| Data | Salary by 30 days or calendar days; 24 and 26 days | the setting is built, only 30 is offered: T-0286 | yes |
| People | Search, department, place, nationality, kind of employment, payment method | built on the server (#1027); **missing on the web** | |
| People | Filter by business unit, and by a recorded registered wage at social insurance | **built here**: `business_unit_id`, `insurance`; web missing | |
| People | Filter by outsourcing company | waits for the outsourcing slice | |
| People | Open the file, edit the salary, add, move, take out | built | |
| People | Why somebody cannot be added | **built here**: `not_movable` (GROUP_OFF, LATER_MOVE, LEAVES_BEFORE); web missing | |
| People | The two cut-off days in the question before a move; the warning of another currency | with the cut-off day and the currency | |
| Team | Approval switch, approvers in order, managers with roles, about the roles | built | |
| Calculation | Six links that carry the group | deductions do; **additions can since #1028 and do not yet** (web). The other pages have no choice of group | |
| Calculation | Part months: daily rate, worked days, leave days, with examples | missing, server and web: T-0287 | yes |
| Shown apart or in the pay | Days before joining | built on the server (`joiner_difference`); **no choice on the web** | no |
| Shown apart or in the pay | A raise inside a month or backdated; leave pay over two periods | missing, server and web: the first is q970-10 in T-0278, the second has no case before the cut-off day | yes |
| Create | Information, people, team | built; cut-off and currency as above | |
| Attendance policies | Hours a day per group of employees | missing, server and web: T-0285 | yes |
| Attendance policies | Exempt employees | built (#1026); exemption from deductions alone: #1032 and #1034 | |

| Row | For | What |
|---|---|---|
| s6b-1 | claude-web | Filters of the people of a group and of the list to add from: the five of #1027, `business_unit_id` and `insurance`; `not_movable` as the reason on a row that cannot be chosen |
| s6b-2 | claude-web | Bug, from reading the code: the page of the calculation settings saves `day_basis` and `proration` only, so a stated `joiner_difference` is cleared by every save. Send it back as it was read, and offer it (`offered_joiner_differences`) |
| s6b-3 | claude-web | The link to the additions carries `group` |
| s6b-4 | claude-orch | T-0285 says that one number of hours holds for the company today. It does not: the day is the contract's weekly hours ÷ the work days of the week, for overtime at most 8 (`payroll.overtime_day_hours` only chooses whether that limit holds). The default policy must be "as in the contract", or amounts change on the first day |
| q1048-1 | claude-backend | done in #1048: `movable_from` and `not_movable` only for a reader with payroll.run.manage or people.employee.read; for the others they are null and a `month` after the next run is 400 `month` OUT_OF_RANGE |
| q1048-2 | claude-backend | done in #1048: `who_leaves_is_told_only_to_who_may_know_it` (the whole list with a leaver; a reader with a role in one group only) |

### S3j web: what overtime and penalties are priced from (claude-web, 2027-01-02)

- Additions tab: the pay group picker, the overtime row with its formula; its form has the amount, the floor of the law in plain words, and the link to the policy.
- Deductions tab: the penalties row with formula and form.
- `has_effect` of the server decides the state of a row; the setting of the source is no longer read for it. A confirmed month keeps the switches it was confirmed with: the questions say so.
- Checks: whole web suite 4840/4840, i18n 32/32, tsc, lint, build, private paths; pictures at 1440 and 390 against the mock. No real server. Draft PR #1028.
- Not here: the full overtime editor (the whole expression), a later slice behind a company switch; the switch of an entered addition or deduction per pay group (#1023) has no control on the web yet.

| Row | For | What |
|---|---|---|
| b1028-1 | done | The legal floor is promised only where the server has it: when the hour is worked out from something other than the full wage, on a day of at most 8 hours. With the full wage the form says that the hour follows "How an hour is counted" |
| q1028-1 | deploy | See the deploy notes of S3i: months confirmed before 0140 |
| q1028-2 | done | For the company the sentence "not deducted now" adds that a pay group with another source can differ |
| q1028-3 | done | A server that does not send `has_effect` is not read as "no effect" |
| q1028-4 | done | The names are shared by every pay group, and the state shown is that of the company |

## Server additions for the run page (claude-backend, 2027-01-02)
Files: `payroll/src/{salary_kinds,runs,columns,run_table,loan_columns}.rs`, the fact lists of `approvals`, `reports` and `ops/builtin_request_facts.sql`, the contract. No migration, no saved amount changes.
- **q1132-5** The approval request of a run has `raises_without_past_count`, only above zero: how many raises the run pays first that leave an earlier month unpaid, whole or in part, one that is open again included (q1140-1). A count only.
- **Loans by type** `columns[].loan_types` and `rows[].loan_types` of getPayrollRunColumns split the three loan items by loan type; `RunTableColumn` takes `loan_type_id` or `loan_type_rest`. The totals
  are those of before. The shape is agreed with the web builder.
- Tests: `salary_db` (the count), `run_figures_db` (absent without such a raise), `payroll_db` (`a_column_of_loans_is_told_apart_by_loan_type`), a unit test of the parts. State of the runs: in the PR.

## S3m web (claude-web, 2027-01-02): what nobody had decided on the pay items page

Branch `task/T-0280-s3m-pay-items-words-web` on #1031. Decided by claude-orch 2027-01-02.

| Row | What | State |
|---|---|---|
| 1 | An own deduction may be called absence or social insurance; the form and the entry in the run warn that the system may take this already | built; needs the server of S3l (#1035) |
| 2 | The insurance rates have a page and a menu entry of their own (`/admin/settings/social-insurance`); `?tab=insurance` leads there, and so does the setup step that asks for the rates | built |
| 3 | The overtime table has no state column | built |
| 4 | One Arabic name for the full wage, «كامل الراتب»; titles of the loan type form and of the trip form | built; the full wage of the server comes with S3l, the two allowance names with its next migration (s3l-1) |
| 5 | "-" only for an allowance without a description; order of the rows by English name from Z to A, ready and own together; the three values of the loan policy in one line on a wide screen | built |
| 6 | The browser tab is named "tab - page" (`usePageTitle`), on every page with the head of the payroll settings | built |
| q1031-7 | "If one of these changes in his attendance of this month" in both texts | built |
| q1036-1 | «تحويل الرواتب» stays as it is | decided, nothing to do |
| q1036-2 | The preview of the entries file warns at a row the system may take by itself as well (`also_taken_by_system`); not at a refused row | built |
| q1036-3 | "Recently opened" has the insurance page under its own name | built |
| q1036-4 | The setup step is called "GOSI rates" / «نسب التأمينات» | built |
| q1036-5 | A late answer about one pay group stood under another one. `useApiLoad` now drops what is given to a `setData` of earlier inputs, so every screen that uses it is covered (loan types of a legal entity, group settings and team too); the question about a switch closes when its group is no longer shown. Tested with a late save and a late second reading; both tests fail without the guard | built |
| q1036-7 | The ready penalty warns in the entry dialog also when the names cannot be read | built |
| q1036-8 | The warning stands in the list of deductions too, beside every description | built |
| q1036-9 | Pictures 18 (company, off) and 19 (group, on) of "Phone bill" | done |
| loading | A turning sign with «جار التحميل» while a tab or a form of the page loads (`LoadingSpinner`). "The company" stays in the group picker and the subtitle of the loans card stays ours until a loan can be forgiven by hand | built; both others decided |
| s3m-1 | On the contract of S3l (#1035): the company's own description of an attendance item (read only for a pay group) and of OTHER; the state per pay group comes with the list, in one request, and the whole setting is read again only when a switch is changed; the switch of the company names the pay group of each run; the two ready deductions, and the warning of the penalty one in its form, the entry and the file | built |
| s3m-2 | Forgiving a loan by hand | server and web, own slice |
| s3m-3 | Paying tickets and trips in the run | server and web, own slices |

Approved at f6e203676; after it: the merges of 65dc5f9dc and of main (5846ffe29, then 6f15e3810), the contract and the generated client of #1035 (706708754, its server code is not in this branch), and rows q1036-2 to -4, loading and s3m-1.

Checks (2027-01-02, on 849df5a0e): whole web suite 4977 passed, i18n 32 passed, tsc, lint, build with budget and private-paths clean. Mock only, no real server.

Merge order: together with #1035. `payrollModel.test.ts` compares the ready types of the page with those of `entry_names.rs`. Its version on main expects 8 of them, so #1035 alone fails it; the version here passes before and after #1035. This branch first and #1035 directly after it keeps both green; until #1035 is there the server refuses the new names and descriptions.

## S3n web (claude-web, 2027-01-02): the editor of the whole overtime formula

Branch `task/T-0280-s3n-overtime-editor-web` on #1036, on the contract of #1039 (27714d761; only its contract and the generated client are here, not its server code). The two contract texts that #1035 and #1039 both change are joined here; whoever merges the server branches has the same place to join.

| # | What | State |
|---|---|---|
| 1 | Company switch `payroll.overtime_whole_formula`, off at the start, beside "How an hour is counted" on the page of attendance-linked pay policies; its text says that it changes nobody's pay and that written formulas stay | built |
| 2 | Switch on: the form of overtime offers two ways, for the company and each pay group: only what the hour is worked out from (as before), or the whole formula. The second starts from the formula in force | built. Two ways and not one: going back to the usual formula would otherwise mean writing its fixed part again. Ours, the source form has one |
| 3 | The formula field for it: variables and allowances in use, and a third list with the 14 functions and true/false, each with what it does. Names of functions, commas and signs can be typed; the name of a variable cannot | built |
| 4 | Comparison signs `= < ≤ > ≥` are offered | decided here: a condition cannot be written without them, and the server takes them. Not in the source form |
| 5 | The line that the law sets the least an hour pays, and that the payslip says so; on the payslip and in the drawer of the amount the line "raised to" stands under the formula. The steps of the usual hour are not shown for a whole formula | built |
| 6 | Switch off again: the written formula is shown, read only, with the line that it stays in force and a link to the setting; the same in the list and for a pay group that follows the company. It can be replaced by what the hour is worked out from | built |
| 7 | Switched off while somebody writes: nothing is saved, and it is said | built |
| 8 | The payment way of overtime | not here: s3n-1, next slice |
| q1036-10 | Today board: refreshed while "mark as read" is being saved, the alerts are read again, so the row does not stay unread | built, with a test that fails without it |
| q1036-11 | Turning an attendance item on or off for a pay group: the message names the group | built |
| q1046-1 | Half a word in the formula when "save" is pressed: nothing is saved, the field says what was dropped, and the next press saves what stands there | built, with a test of these steps that fails without it |
| q1046-2 | While the company's list cannot be read, the form of a group says nothing of the company's formula | built |
| q1046-3 | A sure refusal (NOT_OFFERED) stays sure when the read after it fails | built |
| q1046-4 | What may be written comes from the fresh read after somebody else's change | built |
| q1046-5 | The sentence on the usual price of an hour stands only when his calculated overtime is of the usual formula; before the first calculation it is left out | built |
| q1046-6 | Letters dropped and then followed by a choice from a list: the first press on save saves | built |

- The form of overtime always says `formula`, null to take a whole one back (left out, the server refuses it: REQUIRED). The average in `hour_amount` is never shown as the price of an hour.
- The run table worked out the same average itself (amount over hours, "× price"), and two lists said what the usual hour is worth. Found after the first push: under a whole formula the table has the hours alone, and the sentence is left out.
- Of letters that are no function nothing is kept, and the field says so.
- Checks (2027-01-02): whole web suite 4996 passed (277 files), i18n 32 passed, tsc, lint, build with budget and private-paths clean. Mock only, no real server.
- A wrong number of values in a function is found by the server (asked while typing rests, and at saving), not by the page.
- The mock works out a whole formula in the run, with functions; a base it still does not use. It does not stop the run where a formula cannot be worked out.
- Pictures (ar 1440 and 390, en 1440): `2027-01-02_overtime-editor` in the evidence folder. The source form with its switch on was never seen, so there is no picture to put beside them but the usual form.

## S3o web (claude-web, 2027-01-02): overtime paid in the run or by hand

Branch `task/T-0280-s3o-overtime-payment-way-web`: main (ee3a66cb0) with #1046 merged in, on the contract of #1042 (a5b92fd97; its server code is not here).

| # | What | State |
|---|---|---|
| s3o-1 | What the law asks of overtime paid by hand | open question, not the web's; no screen says anything of it |
| s3o-2 | The form of overtime has the part "payment way", for the company and each pay group: in the run, by hand, or both with a default. A group can follow the company again. Left alone, the way is not sent, so what another person chose meanwhile stays | built |
| s3o-3 | Entering or editing hours asks the way where both are allowed, with the default chosen; with one way outside it is said | built |
| s3o-4 | Run table, the person, the drawer of an amount, payslip: hours paid by hand stand apart with hours, amount and how they were worked out, in no total. A whole formula is said to be of all hours of the month | built |
| s3o-5 | Texts that said the hours of the sheet are "paid by themselves" say "counted by themselves": they may be paid by hand | built |
| s3o-6 | Later changes of hours paid by hand: shown apart in the salary that takes them, in the run's attendance and in the open differences; below zero it is said that more is on record by hand than is due | built |
| s3o-7 | Correction of a payslip: the hours paid by hand are shown, and only those paid with the salary can be typed; when there are none, overtime is not offered. It is said when the data of today give other hours by hand | built |
| s3o-8 | The upload of entries: overtime takes the default way. The sum "to pay by hand" counts amounts alone, because hours have none before the calculation | as the contract has it |
| s3o-9 | Who has his right in one pay group alone cannot read the ways of overtime, so he cannot choose | done with #1069: the ways come beside the names (`overtime_ways`) |

- Nothing says that an amount was paid: that comes with "paid by hand" (S3m-4).
- Checks (2027-01-02): Whole web suite 5094 passed (282 files), i18n 32 passed, tsc, lint, build with budget and private-paths clean.
- Pictures (ar 1440 and 390, en 1440): `2027-01-02_overtime-by-hand` in the evidence folder.

### S3k web: the switch of entered additions and deductions per pay group, and the check of the whole page (claude-web, 2027-01-02)

| # | What | State |
|---|---|---|
| 1 | With a pay group chosen each entered item says whether it follows the company or has its own state; it is switched for the group, or follows the company again. Runs that stand in the way are named. Joining and deleting names stay with the company's list | built |
| 2 | `ItemBase.problem`: the payslip page and the drawer of the person name the items whose formula gives nothing for him, with formula and reason | built |
| 3 | The whole page beside the build sheet, item by item (private evidence, with claude-orch). Repaired here: the form of a loan type is a page with its own address, like the forms of the other items; "add" stands at the head of the loans card; the checkbox for several loans says that the limit of a loan does not change; icons on the two cards of other expenses | built |

| Row | For | What |
|---|---|---|
| s3k-1 | claude-backend, small | The list of pay items does not say the state for a pay group, so the web reads one setting per item, six at a time. `GET /v1/payroll/pay-items?pay_group_id=` with `enabled`, `enabled_inherited` and the version of the setting would be one request |
| s3k-2 | claude-backend, small | `open_runs` of an item does not say the pay group of a run: before the company's switch the web cannot tell which of them stand in the way, so it asks the server |

| q1031-1 to -6 | done | A later change of attendance in a locked month is not priced from a corrected formula, and the sentence says so; following the company again says whether it is on; the company's switch says that groups with their own differ; "these runs have amounts of it" before the server was asked; correcting an earlier payslip does not look at the switch |
| s3k-3 | claude-backend | Attendance items (overtime and the deductions) have no description of the company's own; OTHER takes no description either |
| s3k-4 | claude-backend, when wanted | Two ready deductions are missing (penalty deduction, manual adjustment), and two ready additions wait for their parts (expense claim, business trip) |
| s3k-5 | claude-backend, small | The full wage has two Arabic names: one in the formulas, one in the loan policy. One of them should go |

Checks (2027-01-02): whole web suite 4902 passed on 1f7953ccb (after it only one entry in an i18n test, the texts of the card and the notebook), i18n 32 passed, tsc, lint, build with budget and private-paths clean. Mock only, no real server.

Merge order: after #1028 and #1023.

### S5 server, rest of the run page: moved from another pay group, and the last file (claude-backend, 2027-01-02)

- `employees[].moved_from_group` of the payslips of a run: `{ id, name_ar, name_en }` the group of his latest payslip in an earlier locked run, no trial, when it is another one; null for everybody else, also for who has no earlier payslip. A reader who
  may not see the old group gets the object with three nulls: the sign without the name. Read from the payslips (q1044-1), no table.
  Only locked months count (q1044-6): an earlier month that is open or reopened does not, until it is locked (again).
- `last_entry_file` of a run: `{ at, by, saved, already_saved, refused }` or null, in every answer that holds a run. `by` is an employee (number and names), null for a user without an employee record.
- `GET /v1/payroll/runs/{run_id}/entries-excel/refused`: `{ at, items: [{ row, employee_code, problems }] }`; `problems` as in the check, so the page has the words already. Right: as the upload, because a refused
  row can name somebody of another group.
- Kept in `payroll_run_entry_files` (migration 0147, signed off by claude-db): one row per run, no amount, name or note. What was typed as employee number and does not look like one is not kept: names, ten digits or more, IBANs (q1044-2). Replaced by the next
  saved file, emptied at the lock, at a reopening (q1044-4) and by the job `payroll.run.refused_rows_expire` after 30 days (q1044-3; the counts stay), deleted with the run or its skip. Shown only while the run is open.
- A file sent again saves nothing and leaves the record as it was. A file with only refused rows is refused as before (NOTHING_TO_SAVE), so it is no "last file".
- B1 of the review: a queued lock empties the rows as `app_worker`, which had SELECT only, so it failed. 0147 grants `UPDATE (refused_rows)`; tested through the queue. q1044-5: `saved_at` is the clock, not the start of the transaction.
- CI of 685d2de02, job isolation red: the table had no `id`, which every tenant table has (0147 now: `id` as primary key, one row per run as a UNIQUE
  constraint), and probe sql7 asked for a write right on the table, while the worker may write one other column of it. It asks for the column of the key now.
- Run so far: `cargo clippy --workspace --all-targets --all-features -- -D warnings` clean, contract tests 21 of 21, formatting. **No Rust test run yet**: they come from the CI.

### S3m-3, server: trip and expense claim as ready items, and "paid by hand" (claude-backend, 2027-01-02)
Branch `task/T-0280-s3m3-paid-by-hand-server`, migration 0148, on main ee3a66cb0. Decisions: claude-orch, 2027-01-02.

| Option | Effect | There or new |
|---|---|---|
| Ready additions "business trip" and "expense claim" | In the list of every company. A company that has one of the names as its own keeps its item and its way | new |
| How they are paid at first | Outside the run; the company, or a pay group, may choose in the run or both. **That the reference starts them outside the run is inferred, not proven.** | new (the choice itself: S3f) |
| Their amount | Entered by hand. From an approved request later: T-0270 and T-0177 | later |
| Paid by hand | Every amount outside a locked run is due until somebody records day and optional reference; who recorded it is kept | new, general: an amount of any code in `facts.outside_run` |
| Taken back | With a reason (10 to 300 characters); due again, the record stays. It is listed also when its item or the payslip of the person is no longer in the run: amount 0, nothing to pay | new |
| Right | `payroll.run.pay_outside`, apart from approving, never for oneself (the account owner may). Roles that hold `payroll.run.manage` today get it, and new roles from the payroll maker template; a company can take it from a role; in a pay group the payroll admin and the payment officer have it | new |
| Before the lock | Not recorded: the amount can still change and nobody approved it. The day of payment may be earlier | new |
| Reopening | Refused while a record stands | new |
| Names of two ready allowances («بدل هاتف», «بدل تعليم») | Rows with exactly the old ready names take the new ones (s3l-1) | changed |

**Deploy note (q1047-1).** 0148 briefly locks `role_permissions` and `payroll_runs`. Run it at a quiet time, with no payroll calculation, lock or
reopening in progress. If it stops with a deadlock or a lock timeout, nothing was changed: run it again.

Review of #1047 (approved at a451c4a40; 0148 signed): q1047-1 the note above; q1047-2 taken-back records whose item is gone are listed, with a test;
q1047-3 (decided by claude-orch) the payroll maker template has the right too.
s5-demo-1: the head of an item in the run table file is its name alone; where it belongs is said only for a name that is an addition and a
deduction in the same file, or that a column of the file has too (q1047-6).

The joined migrations 0143 to 0147 (b30ee5ee1, what main becomes) are merged in, so 0148 follows without a gap. Left red on purpose until the
web joins: the map of the group rights and the label of `payroll.run.pay_outside`. Next: CI, then the reviewer reads the merge.

Not in this slice, on purpose:
- The annual ticket: the policy stays stored only. A monthly accrual and its report wait for a look at the reference; no rule of our own instead.
- Whether the amounts of a trip policy are multiplied by days: waits for the same look.

| Row | For | What |
|---|---|---|
| s3m-4 | claude-web | Page part for the amounts outside a locked run (`listOutsidePayments`, `recordOutsidePayments`, `takeBackOutsidePayments`); right PAY_OUTSIDE in `payGroupRoles.tsx` (typecheck is red until then) and its names; names of the two ready items and of the right; the two allowance names; refusal RUN_PAID_BY_HAND |
| s3m-5 | claude-backend, when wanted | A list of what is due by hand over all months; the employee's own view; the payslip PDF says "to be paid by hand" also after it was |

Checks: see the daily report `2027-01-02_claude-backend_T-0280-s3m3-paid-by-hand-server.md`.

## S3m-4 web (claude-web, 2027-01-02): paid by hand

Branch `task/T-0280-s3m4-paid-by-hand-web`, approved at 0df9febd2 and taken into `task/T-0280-joined-0148`; the rows of the review on `task/T-0280-s3m4-rows-web`, on the contract of #1069.

| # | What | State |
|---|---|---|
| s3m-4 | Page "amounts paid by hand" of a locked run: who is due what, what was paid, on which day, by whom; one or several recorded at once with the day and an optional reference; taken back with a reason. A lost answer is looked up, not sent again | built |
| s3m-4 | The state stands in the run, the person, the payslip on screen for HR and the page of payments too; with a link where the run is locked | built |
| s3m-4 | Right `payroll.run.pay_outside` in roles and in a pay group, names of the two ready additions, refusal RUN_PAID_BY_HAND at reopening with a link | built |
| q1047-4 | The way is said before saving: form, typed name, preview of a file | done |
| q1047-5 | The printed payslip is the server's; the employee's own view shows no paid state, because the server does not send it to him | done |
| q1047-7 | An amount below zero is "nothing to pay": no button, in no total. It is said that the system does not deduct it by itself | done |
| q1063-1 | The drawer says it too when the ways cannot be read; an entry that keeps its own way says which (it said only where it goes) | done |
| q1063-2 to -4 | Words: both are counted; the sheet; the minimum that counts | done |
| q1063-5 | Nothing is said of the net while the ways are on their way, so an empty form says nothing of it | done |
| s3m4-1 | What is to be paid by hand counts the amounts above zero alone, one amount per person and code; the excess stands beside it: run, report, person, payslip, table, approval (two new facts) | done, needs #1069 |
| s3m4-2 | Refused as already paid or changed, and the list could not be read after it: that is said, nothing is offered, and closing reads the page anew | done |
| s3m4-3 | A chosen amount whose allowed action changed is out of the choice; taking back holds only the records that were chosen | done |
| s3m4-4 | Sent again and not recorded as paid in the answer: the number is said, not "payment recorded" | done |
| s3m4-5 | Two comments joined | done |

- No record proves that the earlier month was paid, so the text of a negative amount says "worked out to pay by hand", not "paid".
- Checks (2027-01-02): 0df9febd2: whole web suite 5228 passed and 1 failed (a test of the old order, corrected in 78b8588e6). With the rows: whole web suite 5234 passed (287 files), i18n 32 passed, tsc, lint, build with budget and private-paths clean.
- Pictures (ar 1440 and 390, en 1440): `2027-01-02_paid-by-hand` in the evidence folder.

## S3m-4 web (claude-web, 2027-01-02): paid by hand


| # | What | State |
|---|---|---|
| s3m4-5 | Two comments joined | done |


### S7 server: what of the salary is shown apart (claude-backend, 2027-01-02)

Accepted by claude-orch on 2027-01-02. S = how the reference does it, O = our rule from before, P = proposal, accepted. If the reference is seen to do
otherwise, it wins. Order: (b), (c) part 1, a raise inside the open month, (c) parts 2 and 3, (d).

**(b) The days of annual leave on lines of their own (built, migration 0149).** `day_rules.paid_leave_difference` (IN_PAY / OWN_LINES) of the company and of a pay
group, built in IN_PAY; an open run keeps what it was opened with. Lines PAID_LEAVE_BASIC and PAID_LEAVE_ALLOWANCE (`of_code`), no total moves. The rules are in
`backend/crates/payroll/README.md`, "The days of annual leave". Annual leave only. Chosen by us and open to correction: a day is priced as an
absent day is (1 / 30 of the month), a whole month of leave is all of it; a leave approved after the run was calculated or sent does not stop the run.
Release step: OWN_LINES is chosen only after the last api and worker of the release before are gone (bank file).
For the web: a `PUT` of the calculation settings replaces every value, so send `paid_leave_difference` as it was read.

**(c) A raise dated in a closed month.**

| Question | Rule | |
|---|---|---|
| Which months | every month from the date on that a locked real run of ours paid him in, each whole month at the new pay | S/O |
| A month that is sent or approved | the change is refused | P |
| A month that was skipped or is before our first run | not calculated; named, paid by hand | O/P |
| How far back | at most 12 closed months | P |
| The closed payslip | never touched | S |
| The amount | each month calculated twice from the facts it kept, at the old and at the new pay; the difference is what is owed | S/P |
| Basic, contract and recurring allowances | new less old, for the share of the month that was paid | S |
| Items by formula | with the formula that run kept; one that cannot be worked out refuses the change and names the month | P |
| Overtime hours | at the new hour; what was paid by hand stays by hand | P |
| Absence, unpaid leave, sick days, minutes, missing punches, days by hand | priced again at the new pay | P |
| Typed amounts and penalties | stay | O |
| Loans | instalments and consents stay; the difference raises neither the half-wage limit nor the share of a consent | O/P |
| A day of a closed month that changes later | priced at the new pay | P |
| A typed correction | stays | P |
| Rounding | per item and month, then new less old | P |
| Social insurance | no share until counsel answers; the run names the base per month, and it is reported by hand | P |
| End of service, leave pay | follow by themselves; an approved settlement stays | O |
| A second raise | starts from the pay with the first one in it; one change and one month are paid once, guarded in the database, also with two runs at once | P |
| Lowered pay | refused | P |
| He left | his last open month pays it; after it the change is refused and belongs to the final settlement | P |
| He moved to another legal entity | only the months of the entity he is in | P |
| Who pays it | the next open real run he is in; a trial only shows it; with a skipped or deleted run it stays owed; a calculated run asks to be calculated again | O |
| A closed month is reopened | refused while a payslip of it has a correction, so also with a difference that is not paid yet; the refusal names the salary change, and the unpaid difference can be taken back in the corrections of the payslip (changed on 2027-01-02, claude-orch; before: the month pays the new wage itself) | O/P |
| On the payslip | lines per month, for the basic salary and for each allowance, and one for days and hours; what dearer days off cost comes off them | S/P |
| Comparison with last month, bank file | not read as a raise; "other earnings" | S/P |
| Before saving | the form shows the sum per month; saving sends it back and is refused when it changed meanwhile | P |
| Approval | who recorded the raise is a maker of the run; nobody approves his own raise, also not as approver of a group | O/P |
| Old data | a raise recorded before this release creates no difference; who wants only the new wage from now on dates it in the open month | P |

**A raise inside the open month.** A setting of its own, today's rule at the start (the whole month at the new pay). The other way: the days before it at the old
pay, on a line of its own: old less new for those days, by the same share as for a joiner; below zero for a raise, above for a cut. Joined and raised in one month:
the days before joining first.
Built, migration 0151: `day_rules.salary_change_in_month` (WHOLE_MONTH / FROM_ITS_DAY) of the company and of a pay group, kept by the run. Lines SALARY_CHANGE_BASIC and
SALARY_CHANGE_ALLOWANCE (`of_code`). Chosen by us and open to correction: days and minutes taken off come from the days of the
lower pay first, overtime is paid at the days that give the most for an hour and days added by hand at the highest pay (also after a cut); social insurance follows the pay of the last day, as before; another contract or an allowance that starts inside the month counts as such a
change too. Release step: FROM_ITS_DAY is chosen only after the last api and worker of the release before are gone. For the web: a `PUT` of the calculation settings sends
`salary_change_in_month` as it was read.

**(c) part 1 is built, without a migration:** `POST /v1/payroll/employees/{employee_id}/salary-changes/preview` shows what each closed month owes and stores nothing; saving into a
closed month is still refused. Insurable wage before and now per month; SKIPPED, NO_RUN, NOT_PAID and OTHER_LEGAL_ENTITY months are named. The days and minutes are those of the
payslip, the pay before is what is recorded today.

**(c) part 2, migration 0152:** saving with the `check` of the preview stores the change and a correction (T-0203) of each closed payslip; the next run pays it. No new table. Without `check` the
date is refused as before. For the web: show the preview, send its `check`; 409 `check` CHANGED = show it again. The list of corrections shows the unpaid ones and takes one back (`cancel`, MISTAKE); after that
the month owes nothing by itself, but the new pay stays recorded, and a correction of the month from the data of today finds it again. Social insurance: the correction names the insurable wage before and now.

| Row or idea, not planned | |
|---|---|
| q1054-2 (review of #1054) | in some months the basic salary shows 0.00 for the one day that is no leave; the sum is right |
| q1057-2 (review of 0152) | the database does not check that `salary_parts` add up to `net_difference`; the service does, before it saves and again before it prints |
| q1066-3 (closed in #1054) | the group columns BASIC and ALLOWANCES hold the lines that carry a part of them, so the short table adds up to gross; such a line that is asked for as an item leaves its group; the notes stay for item columns only |
| q1066-4 (closed in #1057) | a correction line with half days carries `wrong_quantity_x100` and `right_quantity_x100` (hundredths of a day), only when the days are not whole |
| q1056-1 (before DAY_BASIS or DAYS_BEFORE_JOINING are offered) | built in T-0286 slice A, not reviewed: the days before a salary change are their calendar part of what the month pays, whatever it is counted as |
| q1056-4 | annual leave on lines of its own is shown at the new pay, also for leave days before a raise inside the month; the total is right, only the split between salary and leave line is moved. Said in the README |
| q1056-7, -8, -11 (closed in part 3) | days off that no sheet counts take the lower pay before a day that changes later; the printed steps of a line the cap lowered end at its amount; a comment in the payslip code stood at the wrong place |
| q1057-4, -5, -6, -8 (closed in part 3) | two half days of one code are one day; tests for two saves at once and for a paying run deleted or opened again; days that change before or after the raise; hours by hand when nothing else is owed |
| s7-idea-1 | open a closed month again although it has an unpaid difference of a raise: it would pay the new wage itself. Needs another trigger than that of 0097 and another key to the payslip |

**(c) part 3, migration 0155:** the correction keeps what the days and hours of its month are priced from at the new pay, so a day that changes after the raise is settled at it, and the
raise itself pays what the days settled before it are worth more. Overtime paid by hand is kept as owed: the correction shows it, the run that pays the correction names it among the amounts to pay by hand.
For the web: `salary_change.outside_run` of a correction, `paid_differs` and `outside_run` of a month in the preview, code `SALARY_DIFFERENCE_yyyy_mm` among the amounts outside the run.

**(d) Joined in a month that is closed.**

| Question | Rule | |
|---|---|---|
| Who | joined in a month whose run is locked, without a payslip there, and in the open run now | S |
| How far back | joined at most twelve months before the run; each locked month until his first payslip | P |
| Who decides | the run proposes; HR says yes, or "paid otherwise" with a reason | P |
| The amount | what that run would have paid: its day rules, his days and pay, its kept formulas | S/P |
| Attendance | the days of a confirmed sheet count; without one nothing is taken off, and it is said | P |
| Overtime, additions | entered by HR | P |
| Social insurance | as in (c) | P |
| Loans, penalties, limits | none | P |
| Lines | as `joiner_difference` says | S |
| How often | once per person and month; undecided, it comes back in the next run | P |
| He left, or another entity | as in (c) | P |

**(e) What a raise inside the month was, on the payslip (branch `task/T-0280-s7h-who-changed-the-salary-server`, on #1086, no migration).**
`facts.salary_changes`: first day, days before it, full monthly wage and each part before and after; `changed_by` and `changed_at` for who reads the run,
`reason` and `history_event_id` only with `people.employee.read`; nobody is named on the employee's own payslip, nor in the list of a run.
Proven in `salary_db` (`the_payslip_says_who_changed_the_pay_inside_the_month`). Also: the run file says "Of basic: ...", as its column is called.

**Evidence of (d) and (e), 2027-01-02:** clippy of the whole tree green; payroll --lib 349, late_joiners_db 12, corrections_db 18, outside_payments_db 7,
calculation_settings_db 6, salary_db and sheet_pay_db (one red each, a wrong test set-up, repaired and green). Still to run: permission_matrix, isolation,
written contract against the server. Row q0167-1 (claude-db, small): a decision that was taken back could be made to stand again by SQL of the api role; a trigger in a later migration.

**Review of #1086 and #1093 (2027-01-02), repaired together on #1093's branch**

| Row | Done |
| --- | --- |
| q1086-1 | Who left before anybody decided stays listed in the runs of his last pay group (`left_on`, `problem` LEFT; only PAID_OTHERWISE). `late_joiners::owed_to` tells his final settlement what is open; the settlement itself is built by the agent of the exit area |
| q1086-2 | A month whose first day, pay or sheet changed after the decision is `changed`: no run pays it until it is decided again, and a run calculated before the change is not sent (INPUTS_CHANGED) |
| q1086-3 | A raise dated before such a month says PAID_WITH_LATER_RUN: what it adds is entered by hand |
| q1086-4 | Taking back needs an open run of his pay group, with a test |
| q1086-5 | Words: every month since he joined, at most 12 back |
| q1086-6, later | The locked runs are read group by group when many people are proposed: read `months_of` once for each closed run |
| q1086-1, the settlement | Branch `task/T-0280-s7-owed-months-settlement`, merged together with this one: sending is refused while a month is undecided; confirming and paying also while a run is to pay it and no sent run did; one test for each step. 0167 changed for it and is signed anew |
| q1086-7 | The settlement answers a month itself, with a reason: paid outside, or one of its additions pays it (IN_SETTLEMENT). Payroll keeps who and when. Without the addition, or when the settlement is cancelled, the month is open again |
| q1086-8 | A month of any age is named and answered there. Open: for a month nobody decided about, the settlement shows no amount; the list of an open run does |
| q1111-1 | The payment waits until the run that pays the month is locked (EARLIER_MONTH_RUN_NOT_LOCKED) |
| q1111-2 | Once the settlement is sent, a month its addition pays is not changed to paid outside (409 NOT_DRAFT) |
| q1111-3 | Both amounts are shown; EARLIER_MONTH_PAID_LESS when the addition is lower; the approval request says it and how many months were answered either way |
| q1111-4 | That he was paid outside, answered in a cancelled settlement, is shown by the next one and can be answered anew |
| q1121-2 | An answer names the one it replaces (`replaces`); another one in force is 409 ANSWERED_MEANWHILE, so nobody replaces what he has not seen |
| q1121-7 | The same answer of the same person again stores nothing |
| q1093 B1 | Each part of the pay has its own author (`recorded`); a part that no salary change entered has none |
| q1093 B2 | Only what was recorded before the calculation counts, not before the lock |
| q1093-1 | `days_without_contract` between two contracts |
| q1093-2 | Decided by claude-orch: amounts before and after stay on his own payslip and in the list, without names |
| q1093-3, -4 | Nobody is named to the employee himself, also through the run; the list of a run is tested |

**Raise or correction, and a raise whose closed months are not paid (O28 part 1, migration 0171)**

| Point | How |
| --- | --- |
| Kind | RAISE or CORRECTION, kept with the change and in the employment history; not saying it stays possible |
| Correction | Starts in the open payroll month only |
| Past not paid | An explicit choice with a reason of its own (10 to 300 characters) and the day it was agreed from. Without the choice the closed months are paid, as before |
| Why nothing brings it back | It is recorded from the first day after the last closed month, so closed months go on reading the old pay |
| Who approves | Reads person, months and reason in the run that pays it first. A later raise over those months says that it pays this one too |
| q0167-1 | A decision that was taken back cannot be made to stand again by SQL |
| A month that a later change pays | paid with the amount of that change; lower than the raise, or not for all its days = partly paid, with both amounts (#1119) |
| Who may not approve that run in somebody's place | whoever chose not to pay the past, the account owner excepted |
| Telling people (#1119) | HR picks up to 50, the employee himself too; the notice has the day, no amount and no author; the paper opens with the reader's own rights |
| Evidence | #1108 approved by claude-qa at 36b0d45d3, subject to CI; 0171 signed by claude-db; local: payroll --lib 354, late_joiners_db 16, salary_db 39. #1119 not compiled yet |
| Known limits (q1119-2, -3) | the amount paid in such a month is read from salary changes only: no correction by hand, and an allowance the later change does not name counts as just before the raise |
| Open | the web form, only together with the list of the approver; words and link of SALARY_CHANGED; before sending, the page says that everybody chosen learns that this pay changes (q1119-1) |


## S3m-4 web (claude-web, 2027-01-02): paid by hand


| # | What | State |
|---|---|---|
| s3m4-5 | Two comments joined | done |


## S3p web (claude-web, 2027-01-02): the whole pay items page, element by element

Branch `task/T-0280-pay-items-whole-page-web`, on `task/T-0280-joined-0152`; the comparison itself was made on `task/T-0280-joined-0148` (0df9febd2). All five tabs compared with the approved prototype and the private build sheets, by somebody who built only part of them. The tables are private evidence, with claude-orch. Done here, web only:

| # | What |
|---|---|
| 1 | The tables scroll inside their card, under a head that stays, in three heights. Replaces the earlier decision (whole length): the approved prototype decides |
| 2 | Lines nobody needs are gone from the rows ("nobody has it", "not used yet", "no loans"); the formula stands in an attendance row only for who cannot open its form |
| 3 | Ready additions: expense claim and business trip first, then the rest as before |
| 4 | The choice of a pay group over the attendance items is always there; without own groups it says that the items hold for everybody |
| 5 | Short descriptions of overtime and missing punch in the list, the whole rule in their form; card subtitles and some labels in the agreed words |
| 6 | Looks: badge of a working item, light locked switch, distances, the wage multiple of the loan policy as a plain number |
| 7 | Commit of its own, `b89136cb7`, in joined-0152 already: the formula field takes the keyboard at once after a choice (keys were lost before), and the tests of this page load its sections before the first test |
| 8 | demo-n1: the page of the special cases names the third kind too, exempt from attendance deductions |
| 9 | demo-n2: the employee's file and the drawer of a loan both show the first and last month of the server (q1081-1, -2). The right month for a loan that was forgiven before a month took anything comes from the server |
| 10 | Review rows q1081-3 to -5: the whole rule of overtime and of a missing punch for readers without the form or without the settings; a number of loans that is not shown to the reader is said; tests for skipped and moved months |

| Row | For | What |
|---|---|---|
| s3p-1 | claude-backend, small | Descriptions of six ready deductions (ADVANCE_RECOVERY, DAMAGE_OR_LOSS, TRAFFIC_FINE, PHONE_BILL, PRIOR_OVERPAYMENT, OTHER_DEDUCTION); shorter ones for penalty and manual adjustment |
| s3p-2 | claude-backend + claude-web | Names of the attendance items in the list, the payslip file and the run table: the prototype decides |
| s3p-3 | claude-orch | Delete button on ready and used rows, housing switch, whether a switch or the loan policy saves at once, remaining lines under descriptions, the two extra sentences, long texts of two-level loans |
| s3p-4 | claude-web, small | Ticket family as a switch, titles of some cards, the words of a required field |

Checks: see the daily report `2027-01-02_claude-web_T-0280-pay-items-whole-page.md`.

## Log
- 2027-01-02 claude-backend: S5 run table server written with tests (draft PR); see its section for what was run.
- 2026-12-29 claude-orch: card created after the Owner approved the settings design. Nothing built.
- 2026-12-29 claude-research + claude-orch: S0 done. The law check found a missing legal floor in our end-of-service rules (S4, T-0116 law-280-1).
- 2026-12-30 claude-web: S1 web part built: settings menu, group cards, the four parts of a group, several employees placed at once, today's payroll settings pages under the new menu. Old addresses work. PR to main, waits for review.
- 2026-12-30 claude-web: review of #976 (claude-qa, approved): q976-1 to q976-11 done, q976-12 is a server row. #977 (T-0279 S2 messages, 1e691c06) taken into the branch.
- 2026-12-30 claude-web: S1b web part built on #984; PR #986, draft, waits for #984 and for review.
- 2026-12-30 claude-web: S1d built: people, pay day, attendance source, sharing, candidates, move to another group; rows q988-1 to 3.
- 2026-12-30 claude-web: S1c built: menu, routes and buttons by the role in a group; allowances and loans in the calculation part; `GroupRoles.tsx` removed. PR #988, draft.
- 2026-12-30 claude-backend: server for the page of approvers and payroll managers of a group: PR #984, card T-0250 S3 (lines G7, G8 of the table above have their server part there; the web part is open).
- 2026-12-30 claude-web: S2 web part built on what the server holds: settings home with the menu, pay components in four tabs, the loan policy (the server had it, no page showed it). List of every element with what the server lacks. PR #985, waits for review.
- 2026-12-30 claude-web: review of #985 (claude-qa, changes requested): B1, B2, B3 corrected from the server code, with tests that hold each sentence to its condition; q985-1 to q985-4, q985-6, q985-7 done, q985-5 and the comment of the backend are rows above. New in the PR: the menu on every settings page, a form for new insurance rates.

- 2026-12-30 claude-backend: server for the other tabs of the group page: PR #987, migration 0128. The five points and what is left are listed above (S1, server part).

- 2026-12-30 claude-web: second look of claude-qa on #985: B4 (what a new insurance version reaches; the locked month is named before saving), q985-8 (own version that arrived late) and q985-9 (side nav for a reader without settings rights) done.
- 2026-12-30 claude-backend: S2 server part built: pay items as data, migration 0129, design and element list above. Draft PR on top of #987, waits for claude-db (0129) and one reviewer.
- 2026-12-30 claude-backend: review of #990 (claude-db: 0129 signed off, B1): B1 and q990-3 fixed with tests, the rest are rows above. Waits for the second look at B1.
- 2026-12-30 claude-web: S2 web on the contract of #990 built: list, add, edit, on / off, delete, joining kept. Draft PR, waits for one reviewer. Next: the decision on `/payroll/names` above.
- 2026-12-30 claude-web: review of #992 (approved): q992-1 to -5 and -7 corrected, the rest are rows above.
- 2027-01-01 claude-backend: S4a built: the end-of-service wage counts the allowances of the company's list. Draft PR, waits for one reviewer.

- 2027-01-01 claude-backend: S3a server part built, migration 0131. Draft PR #999, waits for claude-db (0131) and one reviewer.
- 2027-01-01 claude-backend: review of #999 (claude-qa, BLOCK): B1, B2, random codes (s3a-7), q999-1, -2, -4, -5, -6, -7 corrected with tests; s3a-8 and q999-3 are rows above.
- 2027-01-01 claude-web: S3 web part built for the allowances tab: formula field, form, pay group, formula in the run. Draft PR on top of #999, waits for review.
- 2027-01-01 claude-web: merged 7c62b3d61 (#999 with main) into the editor branch; the refusal IN_FORMULA is now in the shared `items/itemTrouble.tsx`. Payroll, loans and mock tests 1704 passed.
- 2027-01-01 claude-backend: re-check of #999: N1 (added days at the full wage, also in corrections), q999-8 (sentence) and q999-9 (three tests) done. 0131 signed off.
- 2027-01-01 claude-backend: #999 approved. The body of `permission_matrix` for a new allowance no longer sends its own code (refused on purpose now). No other test, seed, demo script, e2e or document sends one. Row q999-10 added.
- 2027-01-01 claude-backend: S3b server, steps 1 and 2 (s3w-1, s3w-6) built, no migration. Draft PR on top of #1004, waits for one reviewer.
- 2027-01-01 claude-web: S3b web built (s3w-1, q999-10, q1003-8). Draft PR on top of #1007, waits for S4a and one reviewer.
- 2027-01-01 claude-web: S3b web, second round: the allowance form is a page, wording as in the reference; server rows s3w-7 to s3w-11 written.
- 2027-01-01 claude-web: S3b web, third round: review of #1008 answered, s3b-2 and s3b-3 done.
- 2027-01-01 claude-backend: review of #1007, steps 1 and 2: B1, q1007-2, q1007-3 done. Steps 3 and 4 and `full_month` built, no migration. Waits for the review of these commits.
- 2027-01-01 claude-backend: S3c server built (s3w-7 to s3w-11, s3b-4), migration 0134. Draft PR on top of #1007.
- 2027-01-02 claude-backend: S3h server built, migration 0139, on top of #1013.
- 2027-01-02 claude-web: S3c web built (s3c-1, q1009-3) for #1009.
- 2027-01-02 claude-web, branch `task/T-0280-s3g-web-rows` (on #1012): q1009-6 a formula is saved over a description somebody else changed meanwhile, his description stays and is shown; "somebody changed the way" only when the way did change. q1009-7 after a refused save the form reads again what nobody touched here. q1009-8 the days before joining have the names of the PDF, the allowance by its name on that payslip. q1009-2 looked at, needs the server (its row above).
- 2027-01-01 claude-web: S3d web, part A built: additions and deductions have the form page of the allowances, attendance rows with locked switches, overtime opens its policy. Draft PR on top of #1008, waits for one reviewer. Part B (amount of the attendance deductions) waits for its server contract.
- 2027-01-01 claude-web: S4a web built (q1006-1, q1006-2, q1008-8, q1008-9). Draft PR on top of #1008, waits for one reviewer.
- 2027-01-02 claude-web: S6 web W1 to W3 built, cards T-0284 to T-0289 written. Draft PR on main, waits for one reviewer.
- 2027-01-02 claude-web: S5 web part 1 built. Draft PR on main, waits for one reviewer.
- 2027-01-02 claude-web: S4c web part built: loan policy and types per legal entity, and the two missing settlement texts. Draft PR, waits for the S4c server branch, #1012 and review.
- 2027-01-02 claude-web: S6, review of #1026: B1 (overtime on a public holiday stays), q1026-1 to -6, -8, -9 and W4 built; q1026-7 is in T-0284. From the re-check of #1016, built here too: q1016-9 with one legal entity that has its own loan setting, turning a type off for the company says that it keeps its own; q1016-10 a maximum made its own is no longer held as own when the company goes to "no limit".
- 2027-01-02 claude-backend: S3d server, steps 1 and 2 built, migration 0135. Draft PR on top of #1009. Step 3 (overtime) not started; s3d-1 is a question for claude-orch.
- 2027-01-02 claude-backend: S3f server built (payment way of additions, eight ready additions), migration 0138. Draft PR on top of #1013.
- 2027-01-02 claude-web: S3e web built (s3d-2, s3a-6, q1011-1 to -6). Draft PR on top of #1011 and #1013, waits for one reviewer. Overtime waits for its server step (s3e-1).
- 2027-01-02 claude-web: S3i web built (s3f-1, s3e-2): payment way of additions, ready additions, amounts outside the run. Draft PR, waits for one reviewer and for the server of S3f.
- 2027-01-02 claude-web: S5 web part 2 built (W2, W10, W7), branch `task/T-0280-s5-run-table-web-2`. Draft PR on main, waits for one reviewer.
- 2027-01-02 claude-web: S5 web part 3 built (W8, W9, W11, W13, cells of 0.00), branch `task/T-0280-s5-run-table-web-3` on top of #1033. Draft PR, waits for one reviewer.
- 2027-01-02 claude-web: S5 web part 3, review of #1037 answered: B1 and q1037-1 to -6, each with a test (q1037-6 also with pictures of the move and of a lost answer, not in the repo). Run after it: `payroll/run` and `payroll/payGroups` (28 files, 624 passed), tsc, lint, build. Not run after it: the full web suite, CI, a real server. Waits for the re-check.
- 2027-01-02 claude-web: S5 web part 3 (#1037), main 5846ffe29 merged in. Full web suite 275 files, 4961 passed; tsc, lint, build. Not run: CI, a real server.
- 2027-01-02 claude-web: S5 web part 4 built, branch `task/T-0280-s5-run-table-web-4`, on main (after #1037). Draft PR, waits for one reviewer.
  - Notes on a person of the run (W12): column with the number or a plus, drawer with add, change, delete and previous / next, a button in his own drawer (a phone has no column). Read only in a closed run; those on the reader himself are never shown to him.
  - Files: the table as PDF with the same people and columns as the Excel file, all notes as Excel and PDF; too large, too many and busy are said in words.
  - Filter of the table by bank, asked for with `with_bank` only for who may read the people; no number is asked for. "No known bank" is a choice.
  - The figures' own filter, apart from the one of the table and not remembered: whom the figures are of always stands beside it, the sums are the server's, a failed answer never shows the whole run in its place. The server has no filter by bank for the figures, so none is offered there.
  - From the review of #1037: q1037-7 (a new amount outside the run is not said to change this amount) and q1037-8 (what is paid outside stands in the payslip drawer), each with a test.
  - Checks: full web suite 276 files, 4984 passed, on main 6f15e3810; tsc, lint, build, private paths. Not run: CI, a real server.
  - The test of the move that failed once in CI waits for the last request of the form now; with each answer held back in turn the form still comes complete.
- 2027-01-02 claude-backend: S6b, the settings of a pay group compared option by option; filters by business unit and registered wage, and the reason why somebody cannot be moved. No change of pay. Draft PR on top of #1035; q1035-8 is in it.
- 2027-01-02 claude-web: S5 web part 5 built, branch `task/T-0280-s5-run-page-rest-web`, on #1041 and on the server of #1044. Draft PR, waits for one reviewer.
  - Report: each ring says in its own words that it is empty, amounts from a million on are short with the exact one on hover, focus, tap and on paper, the registration numbers of the company under the title.
  - The last uploaded file above the table in both views: accepted, refused, who and when, the refused rows with their reasons (right to enter amounts, open run), and the way to upload the corrected file.
  - The sign of who was moved into the group this month, with the old group's name where the server sends it.
  - "Process the run again" for a returned run that did not open by itself; the drawers of the old view and of the loans lead back.
  - Review of #1041: q1041-1 to -5, each with a test.
  - What the server still has to send stands in `ai-workspace/reports/issues/2027-01-02_run-page-server-parts.md` (rows 2 and 3).
  - Checks: full web suite 279 files, 5044 passed, on main 9e2f74318 with #1041 and #1044 merged in; tsc, lint, build, private paths. Not run: CI, a real server, any Rust test of #1044 here.
  - Review of #1049: q1049-1 to -7 and s5-demo-2, head 1b121246a. Known limit, accepted: a new note that was saved without an answer and then changed by a colleague before the next save is not recognised, so a second note is added; nothing is written over. Focused tests only; not run: the full suite, CI, a real server.
- 2027-01-02 claude-web: S7a + s6b-2, branch `task/T-0280-s7a-joiner-choice-web`, on #1049. Draft PR, waits for CI and one reviewer.
  - How the days before joining are shown (in the pay, or in a column of their own) is chosen per pay group in the customise drawer of the run table, by who may change the settings of the group. It holds from the next run and changes no figure.
  - s6b-2: the page of the calculation settings shows the choice and sends it back; before, each save cleared what the group had stated.
  - The heads of the table "item by item" are the name of the item alone; only a name that is both an addition and a deduction says which of the two it is.
  - From the re-check of #1049: q1049-8 (a colleague's note with the same words is never taken for the one that was sent, with a test) and q1049-9 ("before this run" in the words of the moved sign).
  - A phone has no customise drawer: there the choice is on the page of the calculation settings.
  - Checks: focused tests, tsc, lint, private paths. Not run: the full suite, CI, a real server.
  - Review rows of #1051 done: a setting the page does not know goes back as it was read (q1051-1), the settings page reads again before a save and changes only what was touched (-2), a formula's allowance shows what is paid (-3), "runs created from now on" (-4), a failed read before the save says that nothing was saved (-5), a choice dropped by the standard table or hidden by the short one is not saved and that is said (-6). Run: calcSettings and tools tests 62 passed, tsc, lint. Not run: full suite, CI, real server.

**Entry bundle (claude-web, 2027-01-02, branch `task/T-0280-entry-bundle-web`, by claude-orch's order).** Entry chunk 100.1 kB before, 53.1 kB after; start-up 449.0 and 402.0 kB.
  - [x] Review rows q1052-1 to -3, own small PR: the sign-in pages do not ask for the page table (the callback does); it has a budget of its own (51 kB, 46.4 kB today), and the build fails when it is not one file; tests for a first try that fails and for a file that never comes.
No strings or code of single pages were in it. A third was the list of files each lazy page needs, and about as much the table of the pages. The lists no longer name files that start-up has loaded; the table is a chunk of its own (`web/src/app/pages.tsx`, 46 kB), asked for together with the session. So a first visit downloads about the same in all, and a new page no longer makes the entry larger. The budgets were lowered to 60 and 445 kB.
Checked: full web suite 279 files, 5,043 tests; typecheck, lint, build; the order of the requests in a browser on a slowed line, signed out. Not run: CI, a real server.
- 2027-01-02 claude-backend: S3m-3 server built (ready trip and expense claim, paid by hand, migration 0148). Draft PR.
- 2027-01-02 claude-web: S6b web (s6b-1, s6b-3), branch `task/T-0280-s6b-group-people-web`, on S7a and on the server of #1048. Draft PR, waits for CI and one reviewer.
  - The people of a pay group, and those who can be added, are filtered by business unit, department, nationality, location, employment type, insurance and payment. What is filtered stands under the tools, each with its way out. A list the reader may not read has no part; one that failed is said and can be read again.
  - Why somebody cannot be moved: the group is turned off, a later move is saved, or he leaves before. Nothing is said to who is not told.
  - Who may neither manage runs nor read employee files is not offered a month after the one the group runs next.
  - The link to the additions carries the group, as the one to the deductions.
  - Review rows of #1053 done: who is chosen and not in the list on screen is counted, named and can be left out, and everybody is named before the move (q1053-1); the month limit comes only from the answer that named the month itself, and no month can be asked for before it (-2); the reason names the group it is about (-3). The list says how many of the group are chosen. Checks: payGroups, calcSettings and tools tests, tsc, lint, private paths. Not run: the full suite, CI, a real server.
- 2027-01-02 claude-web: S3p web built, the whole pay items page compared and the small web differences repaired. Draft PR on `task/T-0280-joined-0152`, waits for one reviewer.

### S7 (b) web: the days of annual leave in columns of their own (claude-web, 2027-01-02)

Branch `task/T-0280-s7b-paid-leave-lines-web`, on #1053 and on the server of #1054. Draft PR, waits for CI and one reviewer.

- The choice stands beside the one of the days before joining: in the customise drawer of the run table, and on the page of the calculation settings. It holds for the runs created from now on and changes no total.
- The run table has "annual leave: basic salary" beside the basic salary and "annual leave: allowances" after the allowances, each with its explanation. The amount's drawer says the days (half a day too) and the share of each allowance. The payslip page names each line as its PDF.
- Not shown, because the server does not send it yet: the rate of a day and the dates.
- Half a day is shown as half a day in the lines of the run and of the payslip. The correction pages still show whole days: the server sends them rounded there. The exact days come with #1057, and the web reads them in a change on top of it (q1066-4).
- The source of an amount of the days before joining is that of its component now.
- q1051-7: after a save without an answer, leaving the choice says "not known", not "not saved".
- Checks: 671 tests (calcSettings, run, payroll, payRunTable, amountPanel), tsc, lint, private paths, pictures in both languages and on a phone (mock). Not run: the full suite, CI, a real server.
- Review of #1066, second round:
  - q1066-1: the comparison with last month counts the days of annual leave under their component, in both months, as `changed_codes` of the server does. A raise in a month of leave reads as a raise. The mock compares in the same way.
  - q1066-2: after a save without an answer the setting is read again, everything chosen is sent at the next save, and every way out says that it is not known.
  - q1066-3: in the short table the basic salary holds its days of leave and its days before joining, and the allowances theirs; so does the file (#1054). To merge together with #1054.
  - q1066-5: the summary and the report put these lines where the table puts them (`apartPlace`).
  - q1066-6: a column of its own is named only when somebody in the run has such a line.
  - q1066-7: the picture of the amount was taken again; a test for a sum of one source and of several.

### S3q, server: the pay items page finished (claude-backend, 2027-01-02)

Branch `task/T-0280-s3q-pay-items-server`, draft PR #1088 on `task/T-0280-joined-0152`. Migration 0162, signed by claude-db (sha256 `22cfeb8c…c6d52`).

| What | Effect |
|---|---|
| Names and descriptions | The attendance lines, ready additions and deductions have the agreed names in both languages wherever the server prints them. Stored payslips keep theirs; names a company changed stay |
| Expense claim, business trip | The switch is locked while nothing fills them (`switch_lock`, 409 SWITCH_LOCKED) |
| Example line of an attendance deduction | `sample` in the base check, worked out by the code of a run from typed numbers; no employee is read |
| Deleting | A used item is refused with the number of people and runs, and the answer offers switching off. A ready item nobody used leaves the list and is offered again |
| Switch of housing | Refused while anybody has housing in a contract, now or planned, with the number. While it is off every write of housing in a contract is refused (409 ITEM_OFF), last by a trigger |
| `first_deduction_month` of a loan | Of a forgiven loan: the month its last schedule began, also after an early payment, a skip or a move |

Rows of the signature: q0162h-1 (order of the locks: open runs before housing) done; q0162h-2 (an item the release before put back) done; q0162h-3 (ended
contract made longer, a person who left) tested: nothing puts an end date of a person back, who returns gets a new file.
Known: an own item of a company with the name of a system line is shown with «(يدوي)» / "(manual)". The web words and the gap in the migration numbers are red until the branches join.
State of the checks: see the daily report `2027-01-02_claude-backend_T-0280-s3q-pay-items-server.md`.

### The run page and the page before it, second look (claude-web, 2027-01-02)

Branch `task/T-0280-run-page-whole-web`, on `task/T-0280-joined-0150` and `task/T-0280-s3m4-rows-web`. Draft PR, waits for CI and one reviewer. No change of the server and of no figure.

- Table, new look: the sign of more stands only beside an amount, a 0.00 still opens; a loan paid out stands with the loans, and the total of the additions, which holds it, says so; the paid days are the number; the last row is "Total" with the number of people under it. The old look is unchanged.
- Filter: every part with more than twelve choices has a search.
- Months and groups: a chip in the row when the pay day is in three days or less, today, or over, as long as the month is not finished or a locked run is not paid (`daysToPay`); a month without a run only when it has people to pay, an earlier one only when the server names it as never run; a locked run that waits for its payment leads to the payment first, in both views and on the page of the group; the page of a group leads to the other groups.
- Sending: the dialog says whom the run pays, the net they get and how many are left out, all from the summary of this calculation (`paidFiguresOf`). While that is read or failed it says so and the run cannot be sent; a reader who is not told who is left out reads that the figures are of the whole run. The words of the run page are the button's ("for consent").
- Repaired after the review of #1084: q1084-1 to -5 and -7; of -6 the words on the run page.
- Open, each a part of its own: approving on the run page, payment by way of payment, undoing a skipped month from the lists, the cut-off day (T-0288), one word for approval in the whole payroll area.

### S3q, web: the decisions of the pay items page (claude-web, 2027-01-02)

Branch `task/T-0280-pay-items-decisions-web`, on the server of #1088 (which contains #1081). Draft PR, waits for CI and one reviewer.

- Switches save at once. He is asked first only when something somebody has is turned off, or when it is not known. An answer that did not come well opens the dialog.
- The loan policy saves each value by itself, for the company and for a legal entity. A refused number stays in its field with the reason.
- What the list said under a name moved to a mark beside it, which opens by press. The warning about the law stands in the form of a deduction.
- Delete stands on every row of the other allowances, the entered items and the loan types, at a legal entity too. A used item says by how many people and runs, and offers to be turned off. A ready item that left the list is offered again in the add form.
- Housing has a switch; while it is off, contracts, drafts, renewals and salary changes say so at the housing amount. Expense claim and business trip have a locked switch with its reason.
- The attendance items have their new names; payslips made before keep the old ones, as their PDF does. The names of the penalty are unchanged.
- The form of an attendance item and of overtime has an example line, worked out by the server from typed numbers.
- Not done here: the two ready loan types cannot be deleted (the server keeps them); tickets and trips are not paid in a run (own server slice).
- State of the checks: see the daily report `2027-01-02_claude-web_T-0280-s3q-pay-items-decisions.md`.
- 2027-01-02 claude-web: S3q web built.

### Approve on the run page, sending as a drawer, the health card (claude-web, 2027-01-02)

Branch `task/T-0280-run-approve-send-health-web`, on #1084. Web only.

- Approve and reject stand on the run page when the server says it is the reader's turn (`can_decide`); send back for changes and the request itself are in the menu. It is the dialog of the request page, with its refusals. The run is read again after the decision, up to about five seconds, because the server carries an ended request over to the run by a job.
- Sending is a drawer with the true figures of q1084-1 and the locks of q1084-2.
- Health card: ring, level, sentence. The share is the checked people without anything that stops their salary, rounded down. It is known only after "check now", because the check is a calculation.
- q955-1: the test is lighter (18 people, 10 on a page): 35.2 s before, 5.3 s after, alone. The page was not the cause: it draws the same rows for 150 and for 600 people.

**Needed from the server (1): sending without confirmed attendance.** Decided: warn and let through. Today `review` answers 409 `run: ATTENDANCE_NOT_CONFIRMED` (`attendance_month.rs`, `gate()`, called by `review_once`), so the web still stops. Needed (names proposed by the server side, S2d of T-0288):
1. The refusal also carries `unconfirmed_people:<n>` and `unconfirmed_check:<mark>`; `review` takes `accept_unconfirmed=<mark>`, as `accept_repeats` does. Another list by then: 409 `accept_unconfirmed` CHANGED with the new mark. One yes for the whole run.
2. The amounts are seen before the yes: calculating takes the mark and gives the final amounts, sending repeats it. The run says that it was calculated so, for how many and by whom; a plain calculation drops the yes; a sheet confirmed before sending asks for a new calculation.
3. `getRunAttendance` says `unconfirmed { people, check }`: people the run pays, if possible who they are.
4. Decided by claude-orch: no company setting.
5. Decided by claude-orch: attendance takes and pays nothing for these people now, overtime included; the sheet confirmed later becomes a difference. The warning says exactly that, with the number of people and of the waiting overtime hours, so the server must send those hours too. The run page and the month keep naming the open sheet. Whether overtime may be paid later is a question for the lawyer.
6. A sheet confirmed after sending does not stop the lock (today `moved_since_sent` does).
7. The yes, by whom and for how many, in the audit log and in the facts the approver reads.

**Needed from the server (2): health without a check.** A cheap share of the month for each legal entity (people, people with something that stops their salary, time), stored by the last calculation or check, so the ring is there when the page opens.

**Needed from the server (3): all months never run.** `unrun` names only the oldest month of a group, so a later one that was never run gets no "late" chip (q1084-8). Needed: every such month.

**Needed from the server (4): the request names whom the run pays.** The facts of a `payroll_run` request carry the people and the net of the whole run, left-out people included, and the page of the request and the inbox can show nothing else. Needed: the people left out and the net of those who are paid, as they were when the run was sent. Built by the server as `left_out_people` and `paid_net_total` (T-0288 S2c); the request page, the line of the inbox and the decision read them, with the attendance facts of S2c and S2d. A request without them says that its net is of the whole run.

**Repair after the review (q1098-1…-7).** The health card is never good while an attendance sheet is not confirmed and says which; the word and the share say when they are only of what was checked. The decision on the run page shows the legal entity and the month, the people paid, their net and how many are left out, with the wait and the doubt of the sending drawer (approving waits for them, rejecting and returning do not), then court deductions, earlier salaries and amounts outside the run. It closes once the decision is stored and is not asked again; if the run has not followed after about five seconds the page says so. The drawer of sending names the legal entity and the month. After a lost answer the run is read again, and a run that was sent is shown as sent. The report of a reader who gets only sums now says that its net includes the left-out people.

### Months, page of a group, filter (claude-web, 2027-01-02)

Branch `task/T-0280-months-group-filter-web`, on `task/T-0280-run-approve-send-health-web`. Web only.

- Menu of a row: send, approve and reject (they open the run page with the question, `?ask=`; that page decides whether the reader may), skip, undo of a skip, handover sheet, bank file, report.
- The name of the step opens the three steps and how the attendance sheet stands. Month names stand over the days. The bar says "data collected" when the sheet is confirmed and no request of the month waits, before the first calculation. Its colour: red when the pay day is over, amber from three days before, blue while it is being worked on, grey otherwise.
- Page of a group: a menu in the head (check of the month, add employees), a filter by state and by month from and to, and the start of the next month once this one is finished.
- Undo of a skipped month in the row of both views and on the page of the group.
- A long part of the filter shows its first ten values and whatever is chosen, then all.

**Left out, needed from the server:**
1. Steps, and whose turn it is, for every pay group: `months/state` speaks of the default group of a legal entity only. Without it a group of the company's own has no approve and reject in its menu, no state of the sheet and no "data collected".
2. A log of what was done with a run (who, what, when): for "activity log".
3. The people added to an open run since it was created or last calculated: for "newly added employees".
4. A search over the months by employee: which group he is in, in that month.
5. The cut-off days of a run (T-0288): the second bar over the days and the change of the period.

### S7 web, part 1: a raise inside the month (claude-web, 2027-01-02)

Branch `task/T-0280-s7g-raise-inside-month-web`, on `task/T-0280-joined-0155`. Draft PR, waits for CI and one reviewer.

- A third choice beside the days before joining and the days of annual leave: the whole month at the new pay, or the new pay from its day. In the customise drawer of the run table and on the page of the calculation settings. Each choice says whether it changes what people are paid: this one does, the other two do not.
- With "from its day" the days before the change stand in a column of their own beside the basic salary and after the allowances, below zero for a raise. The amount's drawer names the days and the wage of each part of the month, as the run kept them; the payslip page names the lines as the PDF does.
- The comparison with last month counts these lines under their component. In the short table and in the sums they stay with it too.
- q1066-4: the correction pages show half a day exactly. Only whole days can be typed there, so the field of a half day starts empty and says so.
- "Edit salary" says for the run it stands in whether the days before the date keep the old salary. (Taken out again in part 2.)
- Tests: `run/raiseInMonth.test.tsx`, and cases in `run/tools.test.tsx`, `corrections.test.tsx` and `calcSettings`.
- Checks: 2170 tests of `payroll` and `me`: 2169 passed, one (`run/runPage.test.tsx`, q955-1) ran into its time limit of 40 s on the loaded machine and passed alone in 35 s. tsc, lint, private paths. Pictures in Arabic and English at 1440 and in Arabic at 390 (not in the repo), on mock data. Not run: the full suite, the build, CI, a real server.
- Review of #1087, second round:
  - B1: "edit salary" says "no month changes" and "this run stays the same" only where it is sure. Where the new amount is in force on some days of a month and not on its last paid one, it says that these days may be paid with it, for this run when it pays from the day, and for every other month, whose rule the web does not know. The message after saving says the same. 6000 generated cases check it day by day.
  - B2: the sentence about the days before the date stands only when the date is in the month of this run, after his first paid day, and the run pays something of the change. It says nothing about the rest of the month.
  - q1087-1 to -4: work days added in the note, as on the PDF; the total of the allowances names the days before a change; the column of an allowance that a formula gives says it too; tests with two changes in one month, and with dates before, in and after the month.

**For the server, after (d)** (decided by claude-orch, 2027-01-02; not in this slice):

| What | State |
|---|---|
| The kind of the change, a raise or a correction of what was recorded wrongly | the server stores a date, the amounts and a reason; no kind |
| A date in a past month without paying the months since | the server pays the difference of each closed month whenever `check` is sent |
| Telling people about the change, and a file with it | later, same row |

The date stays a day and starts on the 1st. The months of a change stand under their component with the month in the amount's drawer; a column of its own comes with the other display settings of a group.

### S7 web, part 2: a raise dated in a closed month (claude-web, 2027-01-02)

Branch `task/T-0280-s7h-raise-in-closed-month-web`, on part 1 (#1087). Draft PR, waits for CI and one reviewer.

- "Edit salary" takes a date in a closed month. Its button then works out what each closed month owes, and only after that the change can be saved. Another amount or date asks for it again. If something changed between the two, nothing is saved and the new figures are shown.
- For each month: every item before, after and the difference, and the wage for social insurance. Months that could not be calculated are named, with the reason.
- Beside the difference and never in it: overtime that was paid by hand (`outside_run`), and the days whose attendance was settled outside payroll (`days_settled_outside`), before and after saving. The correction on the payslip page names the overtime, also when its own amount is 0. Such a correction is not shown as done before its overtime has its place in a run.
- After saving: each month with the link to its correction, and what it means to take one back. The new salary stays then.
- A lower salary in a closed month is refused: the month is named, with the link that corrects its payslip.
- A correction from today's data names days settled outside (q1077-7) and says which later run is in the way (q1077-8).
- A month that was sent and is not locked yet is named with what to do.
- **What a run or a month pays is no longer predicted in "edit salary"** (claude-orch, after the third review round with the same fault). It is said only where the server worked it out for this very change: the closed months, and after saving the runs that have to be calculated. Everywhere else one sentence stands: calculate the run again after saving, it shows the amounts then. The functions that predicted it are gone, with their strings and the generated test of them (`salaryMonths.test.ts`). This replaces B1 and B2 of #1087, and B3, B4 and q1087-5.
- Review of #1097. B1: gone with the above; the row of the run is marked whenever the server names the run. B2: "nothing is owed" only when every month was worked out and none has days settled outside payroll. q1097-1: gone with the sentence. q1097-2: after a save without an answer the form does not say that nothing was saved. q1097-3: the months that were not worked out are named again after saving.
- Tests: `run/salary/pastMonths.test.tsx`, and cases in `salaryModel.test.ts`, `editSalary.test.tsx`, `corrections.test.tsx`.
- Checks: `run/salary`, `payGroups`, corrections, `run/raiseInMonth.test.tsx`, i18n, tsc, lint, private paths. Pictures in Arabic and English at 1440 and in Arabic at 390 (not in the repo), on mock data. Not run: the other payroll tests on this head, the full suite, the build, CI, a real server.

### S7 web, part 3: "edit salary" from the employee's file (claude-web, 2027-01-02)

Branch `task/T-0280-s7i-raise-from-the-file-web`, on part 2 (#1097). Draft PR, waits for CI and one reviewer.

- The pay tab has the button "edit salary" at the contract components, with the rights of the row of a run: write employees and read payroll runs. Somebody without them reads where the amounts are changed, as before.
- It is the same drawer, without a run: it starts with this month, needs no open run, and a date in a closed month works as on the run page. After saving it names the runs the server wants calculated, and the file reads the pay and the current month again.
- q1097-4: nothing is said of calculating a run that lies before the date. q1097-5: a month paid with a later run is entered by hand, the others are paid outside the system.
- Tests: `run/salary/fromFile.test.tsx`, and cases in `editSalary.test.tsx` and `pastMonths.test.tsx`.
- Pictures in Arabic and English at 1440 and in Arabic at 390 (not in the repo), on mock data. Not run: the full suite, the build, CI, a real server.

### S7 web, part 4: a month since joining whose run was locked without him (claude-web, 2027-01-02)

Branch `task/T-0280-s7g-joiner-web`, on part 3 (#1107), with the server of #1093 (contains #1086) and #1111 merged in. Draft PR, waits for CI and one reviewer.

- The run page says how many such months wait for a decision. The panel shows for each: who, when he joined, the locked run, what that run would have paid by item, where the attendance came from, and what is left to do by hand (overtime and additions, social insurance).
- Decisions: paid with payroll, by the first run that is calculated with him in it (the amount on the screen is what is confirmed), or paid in another way with a reason of 10 to 300 characters. Taken back with a reason, where the server allows it. A decision whose facts changed waits again and has to be taken back first.
- What no run can pay says why. What the final settlement pays is only shown here.
- A lost answer: the list is read, and only when it does not show the decision the panel says that it is not known.
- Deleting a run names these people; reopening is refused with the reason; the line on the payslip has its own source and is not called "entered".
- q1107-1: a salary changed elsewhere meanwhile is read again behind the form when it is closed without saving. q1107-2: the sentence about calculating again is for a pay already calculated in an open run from that date on.
- Not here: the same months in the final settlement (#1111), and who changed the salary (#1093).
- Tests: `lateJoiners/lateJoiners.test.tsx`, one case in `run/salary/fromFile.test.tsx`.
- After the review of #1123: q1123-1 to -4. Overtime and additions are entered in this run only while it is open and the month can be paid; a leaver is pointed to his final settlement. The words no longer promise this run. A month that left the list is not taken for a decision that was taken back. A reader is told of a decision, not of his decision. The pictures are from before these words.

### S7 web, part 5: who changed the salary inside the month (claude-web, 2027-01-02)

Branch `task/T-0280-s7h-who-changed-web`, on part 4 (#1123). Draft PR, waits for CI and one reviewer.

- The drawer of an amount that a salary change inside the month moved says from which day, the days before it, each item and the whole monthly pay before and after, who entered it, when and why. Two people who entered parts of it stand each with their own items.
- An item that no salary change entered has no author, and none is made up. A reason the reader may not see is not mentioned.
- The author comes only with the one payslip, so it is read when the drawer opens. If that fails the amounts stay, and it can be read again. If the payslip was calculated again meanwhile with other amounts, its author is not put beside the old ones.
- A payslip that does not name its changes shows the salary of each part of the month, as before.
- Tests: `run/raiseInMonth.test.tsx`. Pictures in Arabic and English at 1440 and in Arabic at 390 (not in the repo), on mock data. Not run: the full suite, the build, CI, a real server.

### S7 web, part 6: a raise or a correction, closed months left unpaid, telling people (claude-web, 2027-01-02)

Branch `task/T-0280-s7j-kind-and-tell-web`, on part 5 (#1126), with the server of `task/T-0280-joined-0171`. Draft PR, waits for CI and one reviewer.

- "Edit salary" asks for the kind: a raise, a correction, or not said (the default; nobody has to choose). A correction starts in the open payroll month only; the form says so before anything is sent.
- A date in closed months gives a choice: their differences are paid (as before, shown before saving), or they are not paid, with a reason of 10 to 300 characters. Then the raise starts on the first open day, and the day it was agreed from goes with it. The form says who reads the reason. If a month is closed meanwhile, nothing is saved and the new first day is shown.
- The run page says how many raises it pays first without their closed months. The panel shows who, both dates, old and new amounts, the reason, and what became of each month between. A month that a later change pays in part shows both amounts and is never called paid. Months without a run of his in the system are not listed, and the panel says that.
- The form and this list ship together (q1108-4).
- The history says the kind and that closed months are not paid. From there HR tells chosen people that the pay changed: the day only. The dialog says that everybody chosen learns of the change, and afterwards who was told, who has no user, and who may open the paper. After a lost answer it can be sent again, nobody is told twice.
- The notice opens the history for HR; about his own pay it has no link, because no page of his shows it.
- After the review of #1126: q1126-1 (the author does not vanish for an allowance outside the company's list), q1126-2 (the days of a second change count since the first), q1126-3 (a leaver whom only an earlier open run still covers).
- Small gap: the list gives an allowance only as `allowance:<code>`. One that is in no payslip of the run shows its code.
- After the review of #1132: q1132-1 (the request itself, where a run is approved, shows the same line and panel, and says when the list cannot be read), q1132-2 and -3 (a sent or approved month is not called locked and paid; a later change "covers" a month), q1132-4 (each raise says that its amounts are those recorded with it, and that a later change for the same day is the one paid). The list already takes the names of allowances that the server of S7k sends (`allowance_names`).
- q1132-5: closed with the fact `raises_without_past_count` of the request, for who may not open the run and for who approves from the inbox list too; see "Run table" below.
- Tests: `run/salary/changeKind.test.tsx`, `people/job/decisionPapers.test.tsx`, `notifications.test.tsx`, `salaryModel.test.ts`. Pictures in Arabic and English at 1440 and in Arabic at 390 (not in the repo), on mock data. Not run: the full suite, the build, CI, a real server.

### Months of every group, log of a run, search by employee (claude-backend, 2027-01-02)

Branch `task/T-0280-months-groups-log-server`, on `task/T-0280-joined-0162`. Server only, no migration. It answers "Needed from the server" (2) and (3) above and the points of the months page.

- `getPayrollMonthOverview`, each group: `steps` (the six steps and whom each waits for, with the payroll managers of the group), `unrun_months` (every month never run, q1084-8), `health` (people, stopped, time of the calculation). `getPayrollMonthState` names the managers of the default group too.
- `getPayrollMonthsOfEmployee`: the group and the run of an employee, month by month, at most 24 months.
- `listPayrollRunAddedPeople`: who came to an open run since its last calculation, or since it was opened.
- `listPayrollRunActivity`: opened, calculated, sent, decided, locked, reopened, skipped, files. A written reason only for whoever may read it, else `reason_withheld`.

**Left out.** (a) A check of a month without a run stores no share: that needs a table. (b) No limit on how far ahead a run may be opened: our notes of the reference say only that the months of a group follow one another, which the server does already; to be looked at again in the reference.

**Rows of the review of #1133, done on `task/T-0287-batch-rows-server`:** q1133-2 (`left_out` in the months of an employee: a payslip the run does not pay), q1133-6 (`run_status` beside who came to a run, and what it means once the run is sent), q1133-8 (tests).

**Open rows:**
- q1133-5: `getPayrollMonthState` counts the waiting requests of the whole legal entity for the default group, the overview only those of the group. The two can show different numbers for the same group.
- q1133-7: whoever decides through a role or a delegation does not see the earlier comments in the log of the run (`reason_withheld`), though he sees them in the request itself.

### Months page and log of a run, web (claude-web, 2027-01-02)

Branch `task/T-0280-months-log-web`, on `task/T-0280-joined-payroll-web`. Web of the server slice "Months of every group, log of a run, search by employee". Draft PR, waits for CI and one reviewer.

- One read of the month overview gives every group its steps, whom it waits for, the months it never ran and its salaries in order. The reads per legal entity (`months/state`) are gone from this page.
- Menu of a run, in the list and on the run page: the activity log by day, and who was added since the last calculation, new ones and those moved here apart. Of a run that was sent the panel says that it covers them only if it comes back (q1133-6).
- The search takes the name or number of an employee too: it names the group that pays him in the month and leads to his payslip. A payslip is not called paid (q1133-2). Only for who may read employees.
- The status card shows the salaries in order of the last calculation before anybody asks for a check. Groups without a calculation are named, and a group with an earlier month that is not finished keeps it from "good".
- q1133-1: nothing on the page says that no month is missing. q1133-3: a month never run is no longer called unpaid, here, in the refusals of a new run and on the page of the month. q1133-4: months after this one are not listed.
- Tests: `landing/months.test.tsx`, cases in `landing.test.tsx` and `landingModel.test.ts`.

**Open:** a month in which nobody was placed is named nowhere (q1133-1, server).

Review of #1141 (text of the employee search, and q1141-1, -3, -4, -5): done in the web. A closed or skipped run no longer says "yet"; a trial is not in the share and its payslip is called a trial; locked and skipped runs are named as not in the share; "no group pays him" is never said, because the page cannot know whether the server told this reader everything. Open rows:
- **q1141-2** the stored health does not name a group whose attendance sheet is not confirmed; the card after a check does. The overview already sends the step.
- **q1141-6** closed, see the run table part below.

### Run table: names, cut-off date in the list, a column for each type of loan (claude-web, 2027-01-02)

Branch `task/T-0280-run-table-names-web`, on `task/T-0280-months-log-web` with the server of `task/T-0280-run-facts-loan-columns`. Draft PR, waits for CI and one reviewer.

- The difference columns have the names payroll people know; what each holds is in the help of the column. The same names stand on the payslip and in the drawers of the web.
- The list of the groups on the months page has the cut-off date, as the other view has.
- A loan item with more than one type of loan in the run has a column for each type, with the server's amounts and sums; what is of no type stands last under the server's name. One type stays one column. The item is hidden or shown as one. A cell leads to the loans, or to the whole item under its own name. The file is asked for the same columns. Only the grouped table of a wide screen splits; the short table and the phone keep the whole item.
- q1140-3: the request, the decision dialog and the row of the inbox say how many raises were recorded without paying earlier months. The form of a raise says that everybody who approves sees the number, and the reason only who may view the run.

**Open, server:** (a) PDF, Excel and `/columns` still print the old names of the difference lines (`payslip_pdf.rs`: `JOINER_*`, `CHANGE_*`, `LEAVE_*`, `SYSTEM_LABELS`; the notes in `run_table.rs`). Until they follow, the screen and the file differ. (b) In the file the payout and the installment of one type have the same name, the type alone; the screen says "paid out" for the first. (c) The employee columns for labels and document number: the server has no labels on an employee and sends no such number with a run, so nothing was built.

With the server batch of `task/T-0287-joined-batch-server`: the employee search says when the run left somebody out although he has a payslip (`left_out`), and the panel of added people goes by the status the server sends with its answer (`run_status`). A draft counts from its opening, also after a skip was taken back (q1141-6).

Review of #1145: q1145-1 and q1145-3 (the notes of a part month for every proration rule) come from `task/T-0287-part-month-web`, joined here. q1145-2: the difference of a salary cut is called "salary change adjustment", on the payslip and in the drawer by the line itself (above zero = a cut), and for the column when the run has a cut. The server's names need the same rule. q1145-4 (a file with only the payout column of a loan type) is answered on the server in `5e442985d`. That review also found point (b) above smaller: with both columns in the file, the server writes the group before equal names. The full suite of the web batch then found `loanPayout.test.tsx` (now one column for each type, repaired) and `payslipNames.test.tsx`: it compares the screen with the PDF's names and is red on the web alone. It passes with `payslip_pdf.rs` of `5e442985d` (branch `task/T-0280-run-table-names-server`), so that commit has to be in main before or together with #1145.

- Tests: `run/newColumns.test.tsx`, `requestFacts.test.tsx`, `landing/attendanceDays.test.tsx`, and the names in the tests of leave and raises. Not run: the full suite, the build, CI, a browser, a real server. No pictures.

### Switches and dropdowns of the payroll settings (claude-web, 2027-01-02)

Branch `task/T-0280-pay-settings-looks-web`, on the run table part. Draft PR, waits for one reviewer.

- In the payroll settings an off switch is white with a thin border and a grey knob, and a dropdown has a light border with its chevron inside, 12 px from the edge. Dialogs and drawers of these pages have it too. Every other page, the run pages included, stays as it was.
- The app shell sets the look (`ControlLookProvider` in `lib/themeScope.tsx`); `Select` and `Switch` ask for it. The switch in the rows of the item tables is a control of its own (`RowSwitch`) and follows it.
- Contrast: border and knob of an off switch keep the 3:1 of `input`. The border of a dropdown is lighter than 3:1; its chevron and its text say what it is (WCAG 1.4.11). Text fields keep the darker border. Focus ring and red border are as before.
- Tests: `app/layout/shellScope.test.tsx`; payroll settings and pay groups run whole. Pictures before and after in Arabic at 1440 and 390 (not in the repo), on mock data. Not run: full suite, build, CI, a real server.

## The payroll words in parts (claude-web, 2027-01-02)
`payroll.json` in Arabic was 495.9 kB of the 500 kB one file may have. The JSON files and the budget are unchanged; the build serves the file in four parts (`base`, `work`, `run`, `settings`) and a page loads those it shows. Table: `web/src/modules/payroll/words/table.ts`; guard: `words.test.ts` beside it. A branch that adds a page, or uses words of another part on one, gets the missing import line from that test.

## Names in the files of a run (#1148, claude-backend, 2027-01-02)
- PDF, Excel and `/columns` name the difference lines with the words of #1145, on old runs too. A loan payout in the file always says «صرف …» (q1145-4). A run is sent for «موافقة»; «اعتماد المسير», «معتمد» and the lock right stay.
- **Release note.** The approval request type of a run is called «الموافقة على مسير رواتب» at companies created from this release on. Existing companies keep «اعتماد مسير رواتب», because the name is a row of theirs that they may have changed. They can rename it in the approvals settings.
- q1145-2, the difference of a salary cut: above zero, so it is called «تسوية تغيير الراتب» / "Salary change adjustment" on the payslip PDF (by the line), in the heads of the run file, its note, `/columns`, the payroll report and corrections (by the code, when anybody in them has a cut). The rule is `calc::is_salary_cut`.
- q1148-1: the list of settlements and the discipline report keep «بانتظار الاعتماد»; they are not about a pay run.

### Words of the server about a pay run: «الموافقة» (written by claude-web, 2027-01-02; for a server builder)

The joined web (`task/T-0280-joined-payroll-web`) says «الموافقة» for the act and for the request about a pay run. What the server prints itself still says «الاعتماد». The rule: the act and the request are «الموافقة»; the button
«اعتماد المسير», the adjective «معتمد», the verb «اعتمد» and the right «اعتماد مسير الرواتب نهائياً (قفل)» stay. Settlements, loans, leave and the other reports keep their words.

| Row | Where (at 37662bae2) | Now | To be |
|---|---|---|---|
| w1 | `payroll/src/lib.rs:272`, name of the request type (also for companies that exist: see how a changed name of a built-in type reaches them) | اعتماد مسير رواتب | الموافقة على مسير الرواتب |
| w2 | `payroll/src/summary_pdf.rs:134`, state of a sent run | مرسل للاعتماد | مرسل للموافقة |
| w3 | `payroll/src/summary_pdf.rs:217` and `:698`, `payslip_pdf.rs:671`, a trial run | مسير تجريبي — لا يُرسل للاعتماد ولا يُقفل ولا يُصرف | مسير تجريبي — لا يُرسل للموافقة ولا يُقفل ولا يُصرف |
| w4 | `payroll/src/run_table.rs:944`, Excel of a trial run | مسير تجريبي: لا يُرسل للاعتماد … | مسير تجريبي: لا يُرسل للموافقة … |
| w5 | `reports/src/payroll.rs:176`, state of a sent run | بانتظار الاعتماد | بانتظار الموافقة |
| w6 | `reports/src/insurance_people.rs:153`, source of the figures | قسيمة المسير المرسل للاعتماد | قسيمة المسير المرسل للموافقة |
| w7 | PDF, Excel and `/columns`: the names of the difference lines | the old names | the names of #1145 |

English stays as it is. Found by a search for «اعتماد» in `payroll`, `tasks`, `reports/src/payroll.rs` and `reports/src/insurance_people.rs`, and in the migrations for lines about a run (none). Tests that quote these words change with them.


### The settings of a pay group, whole page (claude-web, 2027-01-02)

Branch `task/T-0280-group-settings-whole-web`, on `task/T-0285-second-web-batch`. Draft PR, waits for one reviewer.

- Leave settlement and end of service open on the group the reader comes from. Before, they opened on the first one.
- People: "move to another payroll" stands in the line that counts who is shown or chosen; the head of the card keeps "add employees" alone.
- Data: the currency stands in the head of its card; whether the group is on comes last. On a wide screen the menu of the parts stays in view.
- "About the roles" looks like a button. The browser tab names the open part. A new group says its currency as a fixed line.
- Creating a group, second step: a list of who was added, each with his month and a button that takes him out. He then goes back, from the same month on, to the group that paid him before. Who is refused stays in the list with the reason.
- Tests: pay groups and landing whole, payroll settings, rights per group, pay items, settings home: 461 passed. tsc and eslint clean. Pictures of the changed parts in Arabic at 1440 and 390 on mock data, not in the repo. Not run: full suite, build, CI, a real server.

- From the review: the tabs of the settlement settings and of the pay components keep the group of the address (q1152-1). A group of the address that is not there is said, with a list to choose from, and no other is shown in its place (q1152-2). With several legal entities that list names them (q1152-3). Open: with a filter that leaves nobody and nobody chosen, "move" is not shown (q1152-4). After a second press of "create" the last message names the old group twice; one line with the first month would do (q1152-7).

**Open, server:** (1) the currency in an answer payroll reads: today who may not read the company's settings does not see it, S. (2) a filter of the people to add by their present group, S. (3) the first month of a group before it is made, S. (4) filter by outsourcing company, after its decision, S.

**From the review of #1145, server, not blocking (q1145-7):** after a pay cut the employee's PDF calls the difference line "salary increase adjustment", whatever its sign; the screen says "salary change adjustment".
## Three server gaps of the page of a pay group (claude-backend, 2027-01-02)
- SG-1 and SG-6: `GET /v1/payroll/pay-groups` also says `currency` (that of the company) and `new_group_month`, the month a group that is made now runs first. The first month does not depend on the legal entity: it is this month, by the same rule as `month` of the people of a group that never ran.
- SG-2: `GET /v1/payroll/pay-groups/{id}/members` takes `from_pay_group_id`, ids of groups comma-separated as the other filters, with both values of `who`.
- No migration. Test: `payroll/tests/pay_group_members_db.rs`.

### Formula box, settlement settings, drawer of the hour (claude-web, 2027-01-02)

Branch `task/T-0280-pay-items-live-look-web`, on `task/T-0280-group-settings-whole-web`. Draft PR, waits for one reviewer.

- Formula box: the buttons stand under the formula inside the box, "remove" is red with a bin. The final sentence is a box of its own.
- Settlement and leave settlement: each card opens on the own formula. Where none is saved, the rules of the company stand there written as a formula; "in force today" says so, and "save" works only after a change. Opening the page saves nothing. Example, date and versions of a card are folded, as are the formula of a resignation (marked when it has its own), the explanations and the company rules. Nothing was removed.
- A card nobody changed follows what somebody else saved.
- A formula of the shape "wage × the rest of the company rules" shows the wage alone in the box and all of it in the sentence, which is open at first. More than one part is saved between brackets. Any other shape, Article 77 included, stands in the box whole; "edit the whole formula" shows the rest too. Nothing written, or written and taken back: the stored formula stays as it is, its own brackets included.
- From the review: the line "in force today" names the day from which another shown formula counts (q1167-1), and a version saved for a later day is said when the page opens (q1167-2). Open: to the rules, another day, and back leaves the formula of the first day in the box (q1167-3).
- Hours: new words in the drawer, and the example is one sentence with the days of the group; the rest is folded.
- Not possible now: saving the rules of the company unchanged as an own formula.
- Tests: payroll settings, settlement settings, formula, calculation settings: 603 passed before the box showed the wage alone; after it, settlement settings, formula and pay items again; i18n 33; tsc and eslint clean. Pictures in Arabic at 1440 and 390 on mock data, not in the repo. Not run: full suite, build, CI, a real server.

### Name of the KPI addition, allowances in the settlement formulas, server (claude-backend, 2027-01-02)

Branch `task/T-0280-pay-items-server2` from main `96ddad4d1`. No migration.
- ML-1066: ready name of ADD_READY_KPI «حوافز مؤشرات قياس الأداء الرئيسية (KPIs)» (ADD_READY_PERFORMANCE was «حوافز أداء» already). A name a company gave stays. Stored payslips keep the old name (`words` 4 from now on).
- ML-1206: `words.items` of `GET /v1/eos/settlement-formulas` lists the allowances in use for all four formulas; saving and preview take them; `sample.allowances` in the preview. What counts, 0, switched off, and the legal floor: README of `eos`, last section.
- The default formulas and every formula without an allowance give what they gave: the tests of before keep their amounts.
- Open: switching off or deleting an allowance that a settlement formula names is not refused, as it is for the formulas of pay items (payroll does not know the formulas of `eos`).
- State of the checks: daily report `2027-01-02_claude-backend_T-0280-pay-items-server2.md`.

### Pay components and settings of a pay group, what was left (claude-web, 2027-01-02)

Branch `task/T-0280-pay-items-rest`, on main at 96ddad4d1. Draft PR, waits for one reviewer.

- Pay components step by step: allowances, loans, variable pay, deductions. The button "Set up step by step" stands in the head of the page for who may change the components. A step is the tab of the same name (`&setup=1` in the address) with its switches, pencils and "add", without delete and join. "Next" and "Back" go through the steps, "Confirm" ends on the page of the components. Nothing waits for "Confirm": every change is saved where it is made.
- With one pay group alone its page opens at once. "New group" and the link to what holds for every group then stand on that page.
- "Attendance sheet" of a group: the switch and the source are saved as they are chosen. A save that did not work leaves the choice on the screen with "save" and "cancel"; another person's change is still asked about.
- People of a group: the filter button is the sign alone, with its name for screen readers and the number of filters when there are any.
- Exempt people can be filtered by area.
- Words: title of the payment card, text of the travel ticket, by day / by night of a trip policy, "required" on the forms of the pay components.
- **Open, server:** (1) the formulas of a settlement took no single allowance: closed by #1202 and the section below. (2) People of a group by outsourcing: no field of an employee and no parameter of `GET /v1/payroll/pay-groups/{id}/members`. (3) The names of two ready additions (performance, KPI): closed by #1202.
- Tests: 2977 of payroll, settings, end of service and the shell passed; tsc, eslint and i18n clean. Mock data only.
- From the review of #1201: after a save without an answer the next choice is always sent (q1201-1); off and on again brings back the group's own source, as long as the page stays open (q1201-2); the steps say that each change is saved in its step (q1201-3); the text of the deductions names attendance (q1201-4). While a save is under way the card says so; a press in that time still does nothing (q1201-5).

### Allowances in the settlement formulas, name of the KPI addition, web (claude-web, 2027-01-02)

Branch `task/T-0280-pay-items-web2`, on `task/T-0280-pay-items-server2` (#1202) with #1201 joined. Draft PR; goes in together with the server.

- ML-1206: the formula box of a settlement offers the allowances in use. For a formula that names some, each has a field for its amount in the example (nothing typed: 0), and one text says which amount counts in a settlement. The example and the cases below the law or below the company's rules name every allowance of the formula with its amount, 0 included.
- A saved formula that names an allowance switched off since stays: the allowance keeps its name with "(switched off)", and a note says that it counts for whoever still has it. The moment the formula is changed the field refuses it. The server works out no example for such a formula, and the note says so. Who may not read the pay components sees "switched-off allowance" without the name.
- ML-1066: the Arabic name of the KPI addition is that of the server. A payslip calculated before the change keeps the old one on the screen, as in its PDF (q1203-1).
- From the review, not blocking: names of the switched-off allowances from the server for everybody who may read settlements (q1203-2, server); an amount in the example larger than the wage leaves room for (q1203-3). The text on what counts says that an allowance may already be in the monthly wage, as the rules of that day say (q1203-4); the contract still says "every allowance".
- Open: the first row of #1201 left by the review (q1201-6): when the save back to the earlier value is lost too, the warning asks for "save changes" and the button is not shown.
- State of the checks: daily report `2027-01-02_claude-web_T-0280-pay-items-web2.md`.
