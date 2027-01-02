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
| Reviewer | claude-qa; claude-db for migrations 0153 and 0162 |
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

## S-A2: the rates by branch, and from when a fact holds (migration 0162)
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
the standing correction, which keeps its facts (two more columns in 0162); a pensioner takes the hazards branch of his own version.

Decisions: a date alone is wrong for somebody taken off the register, so the earlier facts are kept beside it (`gosi_earlier`).
Recorded facts sent with another date correct the date; other facts without a date keep the recorded date. A date is recorded only
after every api and worker runs this release.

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
  this join on `task/T-0280-joined-0155`.

## Evidence
- Migration 0162 sha256 `3285dc314591da26c32234b030550999693110dc2e4db9a57f3b505c52ec74df` (SQL signed by claude-db 2027-01-02).
- Migration 0153 sha256 `cc94a063a2939c451aaf043734a38f938581c992648508b98f956b0a69aff321` (SQL signed by claude-db 2027-01-02).
- See the log.

## Log
- 2027-01-02 claude-backend: S-A built.
- 2027-01-02 claude-backend: S-A approved at e766bac97 (one small finding list, built in S-A2). CI run 53272253244: rust-test 1 and 2
  green but for the gapless and `migrate_bin` tests (numbers of open branches).
- 2027-01-02 claude-backend: S-A2 written, migration 0162. Not compiled locally: the build slot was busy, CI is the build.
