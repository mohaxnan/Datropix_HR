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
- `contracts/openapi.yaml` (discipline), `backend/crates/discipline/**`, `backend/migrations/0182_*`, `0186_*`, `0185_*`, `backend/bins/api/src/routes/discipline.rs`
- Small additions: `backend/crates/approvals/src/{kinds,requests,overview,notices}.rs`, `backend/crates/payroll/src` (the run that holds a
  penalty), `backend/crates/access/src/catalog.rs`, `backend/crates/people/src/groups/uses.rs`, `backend/bins/worker/src/main.rs`, test registries

## Acceptance criteria
- [ ] The log counts, sorts, searches and pages only what the reader may see; previous and next follow the same list.
- [ ] An exemption takes nothing twice and gives nothing back unasked, in every state of the money.
- [ ] A report becomes a violation only when approved; the employee it is about never reads, hears of or decides it.
- [ ] Every penalty says whether it is the law's; the limits of Labour Law Art. 70 hold for own values.
- [ ] Tenant isolation of the new tables and the permission matrix of the new endpoints.

## Evidence
- Commits: range 1 up to `8d7d13266`, range 2 `e37ff12d0`, range 3 `e04507882`; then deleting a rule (0186), categories with names (0185), a severity can be
  removed, a small call for the switch, one neutral name for a paid back penalty.
- Migration 0182 signed by claude-security (sha256 `75b05cc1d2d4…`, see `backend/migrations/AREA.md`), 0186 and 0185 too.
- CI run 53322154222 (ec6f1eb34), the first that ran Rust tests; no local build (disk). Ours and repaired: `discipline_counters` without UNIQUE
  (tenant_id, id); the employee was not told of an exemption that follows an approval (dropped as a duplicate notice); no words for severity on the
  printed request; the isolation count of the counters. Left: the two gapless-number tests (`db::migrations` and
  `db::migrate_bin`) until 0182 to 0188 are on main together (the fourth server batch); the labels of the two new permissions come with the web branch (#1184). What came after that commit is not compiled yet: the criteria stay unticked until it is green.
- Tests written: `crates/discipline/tests/employee_side_db.rs` (exemption before and after payroll, log, files, report approved / about oneself /
  too late, rules), `bins/api/tests/permission_matrix.rs`, `tests/isolation/src/registry.rs`.
- Release note: every role that reads the violations of OTHERS may now also report them (`discipline.violation.report`), a read-only
  role the company made itself too.
- A rule the company added and never used can be deleted (migration 0186, word of claude-orch). Open: the values of severity are our assumption.
- Later, not blocking: q0186-1, q0185-1, q0185-2 (see `backend/migrations/AREA.md`); q0182-1, tie `employee_id` of an exemption and of a report to its violation with a composite FK.
- The PR needs a money review of its own: exemptions and refunds change pay.

### Web (claude-web, branch `task/T-0299-violations-web`)
- Files: `web/src/modules/discipline/**`, `web/src/modules/me/MyViolationPage.tsx`, the facts of the two requests in `web/src/modules/approvals/**`,
  mocks, and the texts of both languages.
- [x] The log: state tabs with counts, search, filter, sorting, category as a column; the detail knows its place and goes to the one before and after.
- [x] The exemption asks what becomes of money that was taken; nothing is chosen beforehand.
- [x] Report: form, list, page, its request; the screen says that the penalty has an approval of its own after the employee is heard.
- [x] Rules: switch, search, category counts, 1 to 10 steps each as the regulation or the company's own, own rules added, changed and deleted.
- Checks: see the daily report of 2027-01-02.
- [x] Categories: named in two languages, added, renamed, deleted when no rule is in them.
- Open: a review of the last commit; the pages against a real server; q1184-9 (a returned report seen by others) needs the contract.

## Log
- 2027-01-02 claude-backend: design and contract.
- 2027-01-02 claude-backend: all three ranges written and pushed, 0182 signed; waits for the first CI run.
- 2027-01-02 claude-backend: main 611b52f63 joined, run 53322154222 repaired, 0185 written and signed.
- 2027-01-02 claude-backend: the migration of the categories is 0185 now (was 0189), so 0182 to 0188 have no gap in the fourth server batch.
- 2027-01-02 claude-web: the four parts of the web written, draft PR; waits for review.
- 2027-01-02 claude-web: the web approved by claude-qa at e2a28f2dc; then categories with names, the small switch and a severity that can be removed (not reviewed yet).
- 2027-01-02 claude-backend: `task/T-0299-subject-not-told`, on the fourth server batch: a task rule gives no task about a report to the person it is about, by
  name or by a role he holds; the log says SUBJECT_NOT_TOLD (migration 0189, signed), to everybody but him. Nothing compiled, two tests written.
  Open: who may read all tasks still finds there a task about himself that somebody else got.
  After the review of #1190: the notice of a request that waits long leaves him out (q1190-1); the audit log hides the events of a report and its
  request from him and from nobody else (q1190-2, -3); cancelling or taking over the step answers him 404 (q1190-4). 0185 writes two CHECKs in a form a
  dump keeps (signed again), 0189 is signed.
  Rows: q1190-5 a user linked after the report was sent is not left out of approvers, inbox and the notices after the approval; q1190-6 who may read all
  tasks, or holds the role of an overdue task, still finds a task about himself; q1190-7 nobody is told that a task was not handed out, only the
  log says so (needs a new kind of notification with its texts and a migration);
  q1190-8 when the person a report is about is the only one who may read the audit log, nobody in the company sees those events; they stay stored.
  Review: approved subject to CI up to c320a462e (claude-qa), once it is joined into the fourth server batch.
