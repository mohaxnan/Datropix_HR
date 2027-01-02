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

## Open
1. For counsel: the two ages, what is due for an early pensioner who works again, and whether not being registered frees the
   company of anything beyond the payslip. Until answered the usual shares go on for the early pensioner.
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
- Not tested: a running server, and real data.

## Log
- 2027-01-02 claude-backend: S-A built.
- 2027-01-02 claude-web: W1 built; draft PR on #1064. Tests: people, run page, pay settings and payroll (1925; two corrected and run again), tsc, lint. Mock only.
- 2027-01-02 claude-web: q1075-1 to q1075-6 and the sentence of q1064-5; the insurance part stands first, in two columns; the amount drawer of his share has the wage and the company's share.
- 2027-01-02 claude-backend: S-A approved at e766bac97 (one small finding list, built in S-A2). CI run 53272253244: rust-test 1 and 2
  green but for the gapless and `migrate_bin` tests (numbers of open branches).
- 2027-01-02 claude-backend: S-A2 written, migration 0162. Not compiled locally: the build slot was busy, CI is the build.
- 2027-01-02 claude-web: W2 built on the joined tree of #1099, mock only. Evidence in the daily report.
