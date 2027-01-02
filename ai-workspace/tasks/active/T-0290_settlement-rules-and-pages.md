# T-0290 — Settlements: the rules, the last pay and the pages

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR |
| Deliverable | area settlements |
| Role | claude-backend (server slices), claude-web (pages) |
| Owner | claude-backend (S-A) |
| Status | ACTIVE (S-A built, draft PR) |
| Priority | P1 |
| Depends on | T-0122, T-0152, T-0280 S4a |
| Reviewer | claude-qa |
| Branch | task/T-0290-eos-rule-floors-server (S-A) |
| Created / Started / Done | 2027-01-02 / 2027-01-02 / — |

## Goal
No rule of the end of service can pay an employee less than the Labour Law. The later slices of the area (per-group
formulas, settings, the last month inside the settlement, leave settlements) get their own section here when they start.

## Scope of S-A
- In: the legal limits of a new rules version (`POST /v1/eos/rules`), the sign on versions saved below them
  (`GET /v1/eos/rules`, `below_law`).
- Out: the page (claude-web shows `below_law`), formulas per pay group, any change of a saved version or settlement.

## Files / areas locked (S-A)
- backend/crates/eos/** · contracts/openapi.yaml · packages/api-client/src (generated) · this card. No migration.

## The limits
| Value | Limit | Article |
|---|---|---|
| `days_per_year` | 365 at most: with 366 a year of 365 days would pay less than a year | 84 |
| `first_years`, `first_rate_bp`, `after_rate_bp` | the award is never below half a month for each of the first 5 years and a month for each later one, after any length of service | 84 |
| `wage_components` | basic, housing and other; the recurring allowances always count already | 84 |
| `resignation_tiers` | at least 0, 1/3, 2/3, all from 0, 2, over 5, 10 years | 85 |
| `awards` | only a resignation is reduced; no award only for ART_80_DISMISSAL and PROBATION | 84, 85, 81, 87 |
| `leave_wage_components` | basic, housing and other | 111 |
| `leave_days_per_month` | 30 at most | 111 |

## Acceptance criteria
- [x] A new version with a value below a limit is refused: 400 BELOW_LEGAL_MINIMUM at each field, the article in the message.
- [x] A saved version below a limit is listed with field and article, its stored values are not changed, it stays in force.
- [x] A settlement keeps the version it was calculated with.
- [x] More than the law stays allowed.
- [ ] Tests green in CI (see Evidence).

## Decisions taken here (safe side)
- The answer is 400, not 422: this API answers every field problem with 400. The article is in the message and, for a saved
  version, in its own field.
- Two limits were added to the ones asked for, because without them the others can be walked around: `days_per_year` and the
  award policy of each reason.

## Open
1. Decided by claude-orch and built: a draft under a version below the law says RULES_BELOW_LAW with the articles and is not
   sent (409 `rules`) until a lawful version starts after that one and on or before the last day. The page needs its words.
   A last day that is the very day such a version starts: that version is corrected for its own day (q1059-9, migration 0166).
2. Commissions always count in the wage; leaving them out by a recorded agreement (Art. 86) is not built (decided).
3. Saved versions below a limit are named by `below_law`; live data was not looked at.

## Follow-up of the review (after S-A)
- q1059-4: the award and the resignation parts are compared by days with the law's year of 365, so a lawful version with a shorter
  year is not refused. q1059-8: a low first rate over too many years names both values at once.
- q1059-5: one calculated before the check says RULES_BELOW_LAW when it is read, until it is confirmed. No stop, no other amount.
- q1059-6: the liability report returns `below_law`.
- q1059-7: three tests: the last day is the start day; a waiting, confirmed and paid settlement keep their amounts; a version in
  the middle.
- q1059-9: a version is corrected for its own day, with a reason; new table `eos_rule_corrections` (0166), so the files of the slice
  are also the migration, `tests/isolation`, the table seeds of `crates/db/tests` and the restore drill. Every version can be corrected,
  not only one below the law. Before the save `used_by` says how many settlements used it; one already sent says RULES_CORRECTED.
- q1079-1 to -5: the file of the liability report names what is below the law; the report returns the version it used and whether it is
  a correction; the same-day words are the same everywhere; RULES_CORRECTED says what to do; `above_law` names what gives more than the law.

## Evidence
- See the log.

## Log
- 2027-01-02 claude-backend: S-A written. Formatted, contract linted, client generated. The local build slot was busy: CI is the build.
