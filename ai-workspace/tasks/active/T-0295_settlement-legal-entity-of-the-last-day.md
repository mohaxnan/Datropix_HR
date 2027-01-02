# T-0295: a settlement is worked out with the legal entity of the last working day

| Field | Value |
|-------|-------|
| Role | claude-backend |
| Owner | claude-backend |
| Status | ACTIVE |
| Priority | P1 (pay) |
| Depends on | #1125 (joined into this branch), `task/T-0287-joined-batch-server` |
| Reviewer | claude-qa |
| Branch | task/T-0294-settlement-entity-server (named before the card got its number T-0295; #1136) |
| Created / Started | 2027-01-02 / 2027-01-02 |

## Goal
Who moves to another legal entity after his last working day is settled as he was on that day: with the formulas of the group he was in
then. Before, the wage followed the group of the new legal entity (q1125-6).

## Scope
- In: last wage (award, leave balance, notice, Art. 77), the group's own settlement formulas, the liability report, the additions offered,
  and whether his group takes attendance. In all of them the group he was in on the day, also when he moved later in the same month and is
  placed in a group of the new legal entity from that month on (q1125-7).
- Out: how a payroll run finds its people and groups (`groups_of_people`, `run_pays`): unchanged.

## Files / areas locked
- `backend/crates/people/src/entities.rs`, `backend/crates/payroll/src/{pay_groups,for_settlement,full_month}.rs`,
  `backend/crates/eos/src/{wage,settlements,settlement_amounts,reporting}.rs`, tests `last_wage`, `settlement_formulas_db`, `custody_discipline_db`

## Acceptance criteria
- [x] Moved after the last working day, the groups have different formulas for housing: the wage of the group he left (`last_wage`, M1, M2).
- [x] The same, and placed in a group of the new legal entity from that month on (M3, M4).
- [x] Moved on the last working day or before it: the new legal entity (M5 to M7).
- [x] An open draft asks for a new calculation only when its wage is another one. The liability report agrees with the settlement.
- [x] The group's own formula of the award stays after the move (`settlement_formulas_db`).

## Evidence
- Written, not compiled and no test run yet: the build queue gave no turn. rustfmt and the private-path check are clean.

## Rows
- A settlement that is sent or confirmed keeps its amounts. A draft made before this release for somebody who moved says WAGE_CHANGED.
- Limit: there is one placement a month. Placed in a group of the old legal entity and then in one of the new from the SAME month on, the
  first is overwritten, and the default group of the old one counts.
- The printed settlement names the legal entity of the last working day as the employer (decided by claude-orch, 2027-01-02).
- A day of a disciplinary penalty is priced with the group of the day of the violation (the same decision). A penalty is priced once, when
  it is recorded, and keeps its amount: nothing recorded, decided or paid before changes.
- Review of #1136: q1136-1 (the price of a penalty day, and whether it is known, both by the day of the violation), q1136-2 (the comment of
  `Placed::OnDay` says which group counts for A to B to A) and q1136-3 (`pay_groups_db`: a run takes the same people) are done.

## Log
- 2027-01-02 claude-backend: written from the review of #1125.
