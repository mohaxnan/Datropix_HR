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
| Reviewer | claude-qa; claude-db for migration 0155 |
| Branch | task/T-0291-insurance-facts-server (S-A) |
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
- backend/migrations/0155 · backend/crates/people/src/payroll*.rs · backend/crates/payroll/src/gosi.rs, runs.rs, time_locks.rs,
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
- Validation answers 400 as everywhere in this API.

## W1 — the page (claude-web, branch `task/T-0291-insurance-facts-web`, on the server of #1064)
Locked: web/src/modules/people/payrollDetails/**, web/src/modules/payroll/run/InsuranceBasis.tsx (and its two users), the two mocks, the strings.

- The pay tab of the employee's file has two parts from one read, each with its own form: where the salary goes, and social insurance.
- Social insurance: registered (not recorded, registered, not registered), the number (masked, shown whole on request), since when, the
  case and the prior periods (both asked of a Saudi only), the reason of the last change, and the registered wage as before.
- The reason is asked for as soon as one of these facts changes. A hint says that it is kept in clear, and what not to write in it.
- A fact that was not touched or is not on screen is not sent. `gosi_prior_periods` is always sent as recorded: left out, the server clears it.
- Before a save the record is read again and only what was typed goes over it. If his registration was changed meanwhile, nothing is saved.
- The run page: the insurance part of a person and the amount of his share say whether they rest on recorded facts or on an assumption, and why a
  share is missing or smaller, with a link to his file. A payslip calculated before these facts were kept says nothing.
- Said as the way it is calculated now, never as law: the two pension ages (not yet confirmed), and that "not registered" changes the calculation only.
- Not in W1: a list of people whose facts are missing; shares per branch of the insurance (the server does not send them yet).

## Open
1. For counsel: the two ages, what is due for an early pensioner who works again, and whether not being registered frees the
   company of anything beyond the payslip. Until answered the usual shares go on for the early pensioner.
2. The length of the number (1 to 15 digits accepted) is to be confirmed.
3. Release together with W1: the page of today sends `gosi_prior_periods` without a reason, so changing that one field there
   is answered 400 REQUIRED until W1 is out. Everything else on that page goes on working.
4. 0148 to 0154 belong to open branches: the gapless migration test is red until they are merged.

## Evidence
- Migration 0155 sha256 `bdc8e1e05185320ef8e5da0853d1e5bc793ff6dc2d695bf8965c7a783e9b54e4`.
- See the log.

## Log
- 2027-01-02 claude-backend: S-A built.
