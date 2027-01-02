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
- Commits: range 1 up to `8d7d13266`, range 2 `e37ff12d0`, range 3 `e04507882`.
- Migration 0182 signed by claude-security (sha256 `75b05cc1d2d4…`, see `backend/migrations/AREA.md`), 0186 too.
- Compile, clippy and tests: NOT done yet; the disk was below the stop line, CI compiles. The criteria stay unticked until it is green.
- Tests written: `crates/discipline/tests/employee_side_db.rs` (exemption before and after payroll, log, files, report approved / about oneself /
  too late, rules), `bins/api/tests/permission_matrix.rs`, `tests/isolation/src/registry.rs`.
- Release note: every role that reads the violations of OTHERS may now also report them (`discipline.violation.report`), a read-only
  role the company made itself too.
- A rule the company added and never used can be deleted (migration 0186, word of claude-orch). Open: the values of severity are our assumption.
- Later, not blocking: q0182-1, tie `employee_id` of an exemption and of a report to its violation with a composite FK.
- The PR needs a money review of its own: exemptions and refunds change pay.

### Web (claude-web, branch `task/T-0299-violations-web`)
- Files: `web/src/modules/discipline/**`, `web/src/modules/me/MyViolationPage.tsx`, the facts of the two requests in `web/src/modules/approvals/**`,
  mocks, and the texts of both languages.
- [x] The log: state tabs with counts, search, filter, sorting, category as a column; the detail knows its place and goes to the one before and after.
- [x] The exemption asks what becomes of money that was taken; nothing is chosen beforehand.
- [x] Report: form, list, page, its request; the screen says that the penalty has an approval of its own after the employee is heard.
- [x] Rules: switch, search, category counts, 1 to 10 steps each as the regulation or the company's own, own rules added, changed and deleted.
- Checks: see the daily report of 2027-01-02.
- Open: a reviewer who did not write it; the pages against a real server.

## Log
- 2027-01-02 claude-backend: design and contract.
- 2027-01-02 claude-backend: all three ranges written and pushed, 0182 signed; waits for the first CI run.
- 2027-01-02 claude-web: the four parts of the web written, draft PR; waits for review.
