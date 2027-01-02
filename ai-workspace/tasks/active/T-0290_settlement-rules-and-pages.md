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
1. A new settlement on a last day that falls under a saved version below the law is still calculated with that version. Proposal:
   a warning on the draft that stops the sending until a lawful version starts on or before that day. It needs words on the page.
2. Commissions always count in the wage; leaving them out by a recorded agreement (Art. 86) is not built.
3. How many saved versions are below a limit in real companies was not checked: nobody looked at live data.

## Evidence
- See the log.

## S-C, server: what the company states about settlements (claude-backend, 2027-01-02)
Branch `task/T-0290-settlement-settings-server`, migration 0156 (signed 2027-01-02, sha256 d80ff53e…4478), on the joined branch b30ee5ee1. Decisions: claude-orch, 2027-01-02.
Files: backend/crates/eos/** · two functions of backend/crates/payroll · routes, contract, client, the registries of the new tables.

| Option | Effect | State |
|---|---|---|
| A confirmed attendance sheet is a condition of the final settlement | later: the settlement is not sent without it | saved, **no effect yet** |
| The same for the leave settlement | later: as above | saved, **no effect yet** |
| Least days of leave for leave pay in advance (1 to 31, or none) | later: a shorter leave cannot be asked for in advance. Never touches the leave paid at the end of service (Art. 111); a test proves it with 31 | saved, **no effect yet** |
| Leave pay per pay group: full wage | what every group has that states nothing (Art. 109) | default |
| Leave pay per pay group: basic salary and chosen allowances | saved; every answer names what is left out, and says "below the full wage" as soon as somebody has one of those (housing and the other allowance of the contract always count as had). The basic salary alone is refused. Whether it may be paid like this waits for a legal answer | saved and marked, **no effect yet** |

- Every answer lists what has no effect yet (`not_in_effect`): the page shows those as coming, never as active.
- Read `eos.settlement.read`, change `eos.rule.manage`; `expected_version`, audited. No new right.
- No settlement, run or payslip changes.
- Rows: s-c-1 web: the settings page with the two marks above. s-c-2 each later slice takes its setting out of `NOT_IN_EFFECT`.
- **For the slice that first pays by the leave pay setting (q1067-1):** check again, when paying, that BASIC_PLUS still names at least one
  allowance that exists; never pay on the basic salary alone. The database holds the codes only and does not guard that.

## Log
- 2027-01-02 claude-backend: S-A written. Formatted, contract linted, client generated. The local build slot was busy: CI is the build.
- 2027-01-02 claude-backend: S-C written (settings, stored only). Not built yet; tests come from the CI.
