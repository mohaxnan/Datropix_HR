# T-0299: violations: the log, a manager's report, and the rules (server)

| Field | Value |
|-------|-------|
| Role | claude-backend |
| Owner | claude-backend |
| Status | ACTIVE |
| Priority | P1 |
| Depends on | `task/T-0299-violations-server` starts from 3ba196780 |
| Reviewer | claude-qa (never the owner), the migration by claude-db |
| Branch | task/T-0299-violations-server |
| Created / Started | 2027-01-02 / 2027-01-02 |

## Goal
HR works with a complete log of violations and can exempt somebody exactly, a manager can report a violation that becomes one only after
approval, and the company can change the penalties per rule without going above the law.

## Scope
- In, each in its own commits: (1) the log, its details and the exemption; (2) the manager's report; (3) the rules.
- Out: the web screens; the penalty approval, the statement window, the objection and the monthly caps stay as they are.

## Files / areas locked
- `contracts/openapi.yaml` (discipline), `backend/crates/discipline/**`, `backend/migrations/0182_*`, `backend/bins/api/src/routes/discipline.rs`
- Small additions: `backend/crates/approvals/src/{kinds,requests,overview,notices}.rs`, `backend/crates/payroll/src` (the run that holds a
  penalty), `backend/crates/access/src/catalog.rs`, `backend/crates/people/src/groups/uses.rs`, `backend/bins/worker/src/main.rs`, test registries

## Acceptance criteria
- [ ] The log counts, sorts, searches and pages only what the reader may see; previous and next follow the same list.
- [ ] An exemption takes nothing twice and gives nothing back unasked, in every state of the money.
- [ ] A report becomes a violation only when approved; the employee it is about never reads, hears of or decides it.
- [ ] Every penalty says whether it is the law's; the limits of Labour Law Art. 70 hold for own values.
- [ ] Tenant isolation of the new tables and the permission matrix of the new endpoints.

## Evidence

## Log
- 2027-01-02 claude-backend: design and contract.
