# T-0291 — Social insurance: the facts of the person and the calculation that follows them

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR |
| Deliverable | area social insurance |
| Role | claude-backend (server slices), claude-web (pages) |
| Owner | claude-backend (S-A) |
| Status | ACTIVE (S-A built, draft PR) |
| Priority | P1 |
| Depends on | T-0244 S8, T-0280 |
| Reviewer | claude-qa; claude-db for migrations 0153 and 0161 |
| Branch | task/T-0291-insurance-facts-server (S-A), task/T-0291-insurance-branches-server (S-A2) |
| Created / Started / Done | 2027-01-02 / 2027-01-02 / — |

## Goal
HR records what a person is at GOSI, and the payroll takes and pays exactly the shares that follow from it. Until something is
recorded, every payslip stays as it is today. Later slices of the area get their own section here when they start.

## Scope of S-A
- In: five facts on `GET` / `PUT /v1/people/employees/{id}/payroll-details` (registered, number, since when, case, reason of
  the last change), the number in the reveal, the calculation, the mark on open runs, `gosi_basis` and `gosi_reduction` on the
  payslip.
- Out: the page (claude-web W1), a list of people whose facts are missing, nationals of the other GCC states, the printed payslip.

## Files / areas locked (S-A)
- backend/migrations/0153 · backend/crates/people/src/payroll*.rs · backend/crates/payroll/src/gosi.rs, runs.rs, time_locks.rs,
  payslips.rs · contracts/openapi.yaml · packages/api-client/src (generated) · this card.

## What follows from the facts
| Recorded | Employee's share | Employer's share |
|---|---|---|
| nothing | as today | as today |
| registered | as today | as today |
| not registered | none | none |
| Saudi pensioner, of pension age on the first day of the month | none | the hazards share only |
| Saudi pensioner, younger or without a birth date | as today | as today |

## Acceptance criteria
- [x] Without a recorded fact lines and totals are those of the release before (written out in a test).
- [x] A change needs a reason; it is audited, the number only as recorded or not.
- [x] A change calculates nothing: calculated open runs are marked, locked runs and their payslips do not change.
- [x] The number is stored sealed, read masked, and shown whole only by the reveal.
- [ ] Tests green in CI (see Evidence).

## Decisions taken here (safe side)
- The shares stop only on a recorded fact that is clear. Pension age: 60 under the old law, 65 under the new one, Gregorian.
- The day of registration changes no amount. A change of `gosi_prior_periods` needs the reason too, because the shares follow it.
- Another nationality clears the case (q1064-4): it is a fact of a Saudi, and one that stayed behind would take his shares away
  the day he is a Saudi again. It is audited with the reason NATIONALITY_CHANGED; HR records it anew. Whether he is registered
  stays, for it says the same under every nationality and the payslip names it.
- Validation answers 400 as everywhere in this API.

## W1 — the page (claude-web, branch `task/T-0291-insurance-facts-web`, on the server of #1064)
Locked: web/src/modules/people/payrollDetails/**, web/src/modules/payroll/run/InsuranceBasis.tsx (and its two users), the two mocks, the strings.

- The pay tab of the employee's file has two parts from one read, each with its own form: where the salary goes, and social insurance.
- Social insurance: registered (not recorded, registered, not registered), the number (masked, shown whole on request), since when, the
  case and the prior periods (both asked of a Saudi only), the reason of the last change, and the registered wage as before.
- The reason is asked for as soon as one of these facts changes. A hint says that it is kept in clear, and what not to write in it.
- A fact that was not touched or is not on screen is not sent. `gosi_prior_periods` is always sent as recorded: left out, the server clears it.
- Before a save the record is read again and only what was typed goes over it. Nothing is saved when somebody else
  changed meanwhile a fact that the form changes too, or the one the form hangs on (registration, destination); the registered wage is one fact.
- A lost answer is looked up in the record. Found there, it is a save; not found or not readable, the form says that it may have been saved, the next
  press reads first, and closing reads the page again.
- The choice says that it applies to every month that is not locked, and to a closed one that is corrected or reopened (q1064-5). A date comes with the next slice.
- Somebody not registered: only that, the reason, and a warning. His kept number and wage are in the form, not on the card.
- The run page: the insurance part of a person and the amount of his share say whether they rest on recorded facts or on an assumption, and why a
  share is missing or smaller, with a link to his file. A payslip calculated before these facts were kept says nothing.
- Said as the way it is calculated now, never as law: the two pension ages (not yet confirmed), and that "not registered" changes the calculation only.
- Not in W1: a list of people whose facts are missing; shares per branch of the insurance (the server does not send them yet).

## S-A2: the rates by branch, and from when a fact holds (migration 0161)
| Row | Built |
|---|---|
| Rates by branch | `GosiRate.branches` (annuities, SANED, hazards). The ready versions have their split; a version entered may have one, which must add up (400 `branches`), or null. The payslip keeps the rates and shows each branch's part of the two shares; the highest rate takes the rounding. Older payslips say nothing. No amount changes. |
| q1064-5 | `gosi_applies_from`, the first day of a month, null = every open month. The months before keep their facts, also in a correction or a reopening. A correction names it: `insurance_fact_changed`. |
| q1064-6, -7 | ASSUMED for a citizen of another Gulf state, and for a registered Saudi of pension age without a recorded case. |
| q1064-8, -11 | Contract text: the two ages are to be confirmed by counsel, `false` describes the calculation and not the duty; the number at GOSI named in read, reveal and save; a sent or approved run is refused at its lock. |
| q1064-9 | Another nationality clears the written reason with the case. |
| q1064-10 | Another nationality, or another birth date of a Saudi, marks the calculated runs; 409 PAYROLL_BUSY while one is worked on. |

Rows of the review of S-A2 (q1078): facts that begin later are asked about (409 LATER_FACTS, KEEP or DROP); the whole timeline is read;
with a date on the record other facts need one; the locked months a save reaches are named; `insurance_fact_changed` compares with
the standing correction, which keeps its facts (two more columns in 0161); a pensioner takes the hazards branch of his own version.

Decisions: a date alone is wrong for somebody taken off the register, so the earlier facts are kept beside it (`gosi_earlier`).
Recorded facts sent with another date correct the date; other facts without a date keep the recorded date. A date is recorded only
after every api and worker runs this release.

## S-B: the list of the employees and their social insurance (server, no migration)
Branch `task/T-0291-insurance-people-server`, on the joined tree. Locks: `payroll/src/{insurance_people,gosi,calc,runs}.rs`,
`people/src/payroll.rs`, `reports/src/insurance_people.rs`, `routes/payroll_insurance.rs`, the contract.

`GET /v1/payroll/insurance/people` and `GET /v1/payroll/insurance/people/export` (Excel). Each row is one employee in the month his pay group
runs next: the open run, else the month after the last locked one, else this month. No amount changes.

| Filter | Values | Effect |
|---|---|---|
| `legal_entity_id` | one of the company's | only its employees; unknown: 404 |
| `q` | up to 100 characters | part of a name or the employee number |
| `nationality_group` | SAUDI, GCC, OTHER | GCC without Saudis |
| `regime` | SAUDI_LEGACY, SAUDI_NEW, NON_SAUDI | the law the run uses, recorded or assumed |
| `registered` | YES, NO, NOT_RECORDED | as recorded for that month |
| `basis` | RECORDED, ASSUMED | as the payslip will say |
| `case` | ACTIVE, PENSIONER, NOT_RECORDED | as recorded for that month |
| `issue` | the nine below | employees with that remark |

| Remark | Stands when | Assumed |
|---|---|---|
| REGISTRATION_ASSUMED | nobody recorded whether he is registered | yes |
| REGIME_ASSUMED | the law of a Saudi follows his hire date | yes |
| PENSION_AGE | a Saudi of pension age without a recorded case | yes |
| PENSIONER_USUAL_SHARES | a pensioner whose usual shares go on | yes |
| GCC_UNVERIFIED | a citizen of another Gulf state, counted as every non-Saudi | yes |
| NO_BIRTH_DATE | a Saudi with shares whose age nobody knows | no |
| WAGE_DIFFERS | the recorded registered wage is neither the contract's nor what the bounds make of it, for a full month | no |
| NO_CONTRACT | no contract in that month: nothing is taken | no |
| NO_RATE | no rate version in force: nothing is taken | no |

Decisions: the calculation and the list share `gosi::in_month` and `GosiTerms::contribution`, moved out of the calculation without a change of
a figure. A reader by a role in a pay group sees the people of that group and no identity number. The list is about one month per
group, so it tells nobody about a later leaver.

Review of #1091, repaired on the branch of S-E: (q1091-4) the age only for a reader of every employee file, like the identity number.
(q1091-3) a run that was sent or approved: the figures of its payslips, and the row says so (`from_payslip`); registered, case and remarks
stay those of today. (q1091-1) one row per employee and group, when two next runs pay him. (q1091-2) in no next run: the first month his
group still owes him, and only for who moves people or reads their files
(q1091-5: also somebody who was employed only between two next runs). The file says where the figures of a row come from (q1091-6), and uses
the words of the page (q1122-1).

What the page still does not have after S-B, so the web must not name it:
1. A policy: no column, no filter, no chooser (S-C).
2. Giving a policy to one or many (S-D), and so no ticking of rows with an action.
3. The file of ticked people only: the file always has everybody who matches the filter.
4. A filter by age: the row has the age, the server does not filter by it.
5. The difference from the authority's own record: WAGE_DIFFERS compares only with the wage HR typed (the contributors file is T-0174).
6. Changing insurance facts by a file.
7. Commissions in the contribution wage (S-E, below).

## S-E, first half: the fixed monthly commission in the contribution wage (server, migration 0169)
Branch `task/T-0291-insurance-commission-server`, on S-B. Decided by claude-orch 2027-01-02. Money review: required.

| Option | Values | Effect |
|---|---|---|
| `counts_commission` of a new rate version | true | the wage is basic + housing + the amount of COMMISSION_ALLOWANCE entered for him, then the lowest and highest wage, then his days of the month |
| | false | basic + housing |
| | left out, null | as the version of this law that holds on that day until now: a page that does not know the field changes nothing |

- Each law (two for Saudis, one for others) has its own versions. The ready rates of next July do not end the choice.
- The commission typed into the run of one month never counts. The page says so plainly. Over which period it would be averaged is a question
  for counsel; until then the contribution wage of people with changing commissions can be too low.
- 409 `effective_from` LOCKED_MONTH only when a version changes what counts in a locked month. Other versions are still taken from any day:
  the page of today relies on it, it names the locked months the date reaches, says that they stay, and saves.
- Found on the way, a fault of its own: a run calculated before a new rate version did not ask for a new calculation by itself, whatever the
  version changed; sending it was refused with the reason. Now the
  version marks it. q0173-1: a version entered while a run is calculated, checked or locked is refused (409 `month` PAYROLL_BUSY).
- Money review of #1116, repaired: (q1116-1) sending and locking hold the rates before the savepoint, so until the commit. (q1116-2) the web
  fixtures have the new fields. (q1116-3) a version says from which day the next entered one holds (`next_entered_from`); the page names it.
  (q1116-4) a rate of NON_SAUDI marks the runs of pensioners it stands in for. (q1116-5) the test polls until the calculation waits.
- Deploy: nobody enters a rate version until every api and worker runs this release. Migration 0169 (before: 0173) signed by claude-db
  2027-01-02, sha256 `22f2935594600d52d23bc518b7bfdb9bde2b3591ffa2baf2a03034e62630b957`.
- The list and its file have `insurable_commission`; WAGE_DIFFERS compares with the same wage.

## S-B, the page (claude-web, branch `task/T-0291-insurance-people-web`, on the server of S-E)
Locks: `web/src/modules/payroll/paySettings/insurance/**`, `useSearchedPages.ts`, `PaySections.tsx` (the insurance page), the words
`paySettings.insurance`, `web/src/mocks/insurancePeopleMock.ts`.

- `/admin/settings/social-insurance` has two tabs: the rates as before, and the employees (`?tab=people`).
- The list: search, legal entity (when there are several), a drawer with the six filters of the server, the report, and a table with
  employee, identity number, nationality, age, regime, both rates, their sum, remarks and the source of the figures (the words of the file).
  The next page is read when the end comes into sight, or by the button.
- The details of a row: each remark with what it means, his facts, the month, the wage, both shares, the rates by branch. The facts are
  changed in his file only; the way there stands for who may read it.
- Said on the page: "—" where nothing can be said, 0% where nothing is taken; the pension age as the one the calculation uses, never as law.
- Not named: everything in the list above ("What the page still does not have"). The fixed commission is named, as an explanation of the wage.
- A payroll manager of a pay group has the page in the settings menu, and as an employee without settings in his own menu; without the
  rates tab. The file of who may export only some of the groups names them, before and after the download (q1122-1, -4).
- The source of the figures is a sign in the row, its words are over the table and in the details, so the table fits at 1440 px.

## W2: the dates and the branches on the pages (web of S-A2)
- His file: another registration or case asks from when (from the beginning, or from a month); the date alone can be corrected; both need the
  reason. The card shows what holds today and, once a date is recorded, every month from which something else held or will hold.
- Facts that begin later: the form asks nothing by itself. It shows what the server names (LATER_FACTS) with the choice to keep them (chosen
  at first) or to remove them; another date or another fact drops the choice. Nothing is saved until then.
- After a save: the locked months the server names, each with a link to its correction for who may correct. The page does not say that their
  shares differ: the list starts at the first month that reads otherwise, and a later one may read as before. After a lost answer there is no list.
- Rates: a version can be entered by branch, and the list shows the branches. An empty field takes nothing; both sides must add up. After a
  lost answer a version counts as saved only with the same branches.
- The insurance part of a person in the run shows both shares by branch. The correction says when a fact of his insurance has changed.
- The employee form says that nothing was saved while a run that pays him is being worked on.
- Review of #1118. B1: the hint of the day says that a date corrected alone moves the facts, and that "from the beginning" leaves locked months
  and kept later facts as they are. q1118-1: no day is preselected, for any change of the two facts. q1118-2: the correction names the payslip or its
  last correction. q1118-3 stays: the server refuses it too.
- Not built: the locked months of a change of nationality or birth date (the server does not name them there).

## S-E, the page (claude-web, branch `task/T-0291-insurance-commission-web`, on S-B's page joined with W2)
Locks: `GosiRateDialog.tsx`, the rates in `SettingsViewPages.tsx`, `run/InsuranceBasis.tsx` and its two places, `hub.gosi` of the words.

- Every rate version says whether the fixed monthly commission counts. A new one begins with what holds on its day until somebody chooses, and
  sends what is on screen. Figures, branches and both limits come from the version of that day too.
- After a change the page offers the other laws the same choice: a version and a confirmation each, only those that differ.
- A later version entered by the company that says otherwise is named with its day, before and after saving.
- LOCKED_MONTH: said before sending when the runs can be read, and at the date when the server refuses. PAYROLL_BUSY: what was typed stays.
- After a lost answer a version counts as saved only with the same choice.
- The insured wage is explained by the commission in it in the run (insurance part and the amount of his share) and in the list of employees.
  The two texts that said "basic and housing only" name the choice now.

## Open
1. For counsel: the two ages, what is due for an early pensioner who works again, and whether not being registered frees the
   company of anything beyond the payslip. Also the sentence `payrollDetails.insurance.noShare` (people.json): "a missing
   registration may delay his salary and affect the company's compliance" states a consequence and is to be confirmed (q1075-7).
   Until answered the usual shares go on for the early pensioner.
2. The length of the number (1 to 15 digits accepted) is to be confirmed.
3. Release together with W1: the page of today sends `gosi_prior_periods` without a reason, so changing that one field there
   is answered 400 REQUIRED until W1 is out. Everything else on that page goes on working.
4. 0149 to 0152 belong to open branches: the gapless migration test is red until they are merged.

## Money review of S-A2
- q1078-9: the latest facts again, from before other facts, were taken for a moved date: the 409 did not name them and KEEP dropped
  them. Now a date is moved only when nothing else begins after it. Two cases and every timeline over five months are unit tests.

## For the join with the salary changes (#1056, #1057, #1077)
- q0162-4: every place that saves a correction stores `gosi_regime` and `gosi_reduction` of what stands, as `give_back_held()` does
  (`record_raise()` too), with a test: a correction that changes the insurance facts, a raise, another correction. claude-backend does
  this join on `task/T-0280-joined-0162`. Done in ced432189.
- q0162-5: nobody types a share in a correction (400 NOT_ALLOWED); shares HR keeps do not move and change no fact. Tested in
  `insurance_facts_db.rs`.

## Evidence
- Migration 0162 sha256 `3285dc314591da26c32234b030550999693110dc2e4db9a57f3b505c52ec74df` (SQL signed by claude-db 2027-01-02). In the joined tree it is 0161, only the number changed: sha256 `7f372b42c66058e65766f74fc0dbfd6dd9bea944f7194e63f74c2792a4a09729`, signed by claude-db 2027-01-02.
- Migration 0153 sha256 `cc94a063a2939c451aaf043734a38f938581c992648508b98f956b0a69aff321` (SQL signed by claude-db 2027-01-02).
- #1078, CI run 53279374712 on d71a02e74: clippy, contract, isolation and restore drill green; Rust tests 981 of 982, 967 of 969 and 954 of
  954. Red: the gapless test and `migrate_bin` (numbers of open branches), and `a_payslip_says_what_each_branch_takes`, whose comparison
  counted the days of February as those of January. The test was corrected; the rest of it has not run yet.
- q0162-4 and q0162-5 (joined tree only): not compiled and not run yet, the run of the joined tree shows them.
- S-B, CI run 53286360276 on 99045db47 (#1091): clippy and contract green. Passed: `the_list_says_what_the_run_takes` (every row against the
  payslip of the calculated run), the remarks and filters, the next month after a lock, the file and its audit event, and every test of
  S-A and S-A2, also the ones above that had not run. Red and ours: `who_reads_and_exports_the_list`, two test numbers shared one index,
  repaired, NOT RUN AGAIN YET. Red and of the joined tree: isolation (a comment inside a query), the permission matrix (a pay group window; one
  settlement path listed twice), `whole_payslip_db`, two exit case tests and one of `sheet_pay_db`. The matrix stopped before it reached all
  rows, so the two rows of S-B are not proven yet.
- Not tested: a running server, and real data.

- S-B page: typecheck, lint, build, 635 tests of the payroll settings, the settings and the app shell, 32 of the words: green. Pictures of the
  mock at 1440 and 390 px in Arabic and at 1440 px in English looked at. Not run: a real server, CI, the whole suite.

## Log
- 2027-01-02 claude-web: the page of S-E built; draft PR.
- 2027-01-02 claude-web: review rows q1122-7 and q1129-1 to -3 done on the page of S-E, joined with the last head of the server.
- 2027-01-02 claude-web: q1122-1 to -6 repaired, the server's file in the words of the page joined (c7f5de365).
- 2027-01-02 claude-web: the page of S-B built on #1116 at 39aa2b6bf; draft PR.
- 2027-01-02 claude-backend: S-B written (list, file, contract, tests). Not compiled locally, CI is the build.
- 2027-01-02 claude-backend: S-A built.
- 2027-01-02 claude-web: W1 built; draft PR on #1064. Tests: people, run page, pay settings and payroll (1925; two corrected and run again), tsc, lint. Mock only.
- 2027-01-02 claude-web: q1075-1 to q1075-6 and the sentence of q1064-5; the insurance part stands first, in two columns; the amount drawer of his share has the wage and the company's share.
- 2027-01-02 claude-backend: S-A approved at e766bac97 (one small finding list, built in S-A2). CI run 53272253244: rust-test 1 and 2
  green but for the gapless and `migrate_bin` tests (numbers of open branches).
- 2027-01-02 claude-backend: S-A2 written, migration 0162. Not compiled locally: the build slot was busy, CI is the build.
- 2027-01-02 claude-web: W2 built on the joined tree of #1099, mock only. Evidence in the daily report.
