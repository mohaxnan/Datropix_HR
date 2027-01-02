# T-0327: violations, second part: expiry, severities, reason per rule, telling by a task (server)

| Field | Value |
|-------|-------|
| Role | claude-backend |
| Owner | claude-backend |
| Status | REVIEW |
| Priority | P1 |
| Depends on | main 96ddad4d1; migration 0190 (T-0326) merges before 0191 |
| Reviewer | claude-qa (never the owner), the migration signed by claude-orch |
| Branch | task/T-0327-violations-second-part |
| Created / Started | 2027-01-02 / 2027-01-02 |

## Goal
A violation stops counting after the days the company chose and says so; the severities are the company's list; a rule may do without a
reason; HR may tell the employee instead of the system.

## Scope
- In: server, contract, migration 0191, tests. Settings `discipline.violation_expiry_days` (1 to 180, default 180) and
  `discipline.tell_by_task` (default off).
- Out: the web screens. Left open because not seen clearly: changing or voiding a decided violation without an objection (the objection
  and the exemption cover what was seen), recording a penalty as already applied, other limits than those of the law.

## Files / areas locked
- `contracts/openapi.yaml` (discipline), `backend/crates/discipline/**`, `backend/migrations/0191_*`, `backend/bins/api/src/routes/discipline.rs`
- Small additions: `backend/crates/tasks/**`, `backend/crates/approvals/src/{requests,engine,notices,overview}.rs`,
  `backend/crates/reports/src/{request_print,discipline}.rs`, `backend/crates/payroll/src/{full_month,calc}.rs`, `tests/isolation/**` (q1193-2), `backend/crates/alerts/src/kinds.rs`, `backend/crates/today/src/notify.rs`, `backend/crates/tenancy/src/settings.rs`, `backend/crates/payroll/src/inputs.rs`,
  `backend/bins/api/src/routes/{approvals,tasks}.rs`, test registries

## Acceptance criteria
- [ ] One rule decides both the repeat count and the state EXPIRED; rows from before keep 180 days; no money changes.
- [ ] A company adds, renames, orders and switches off severities; what holds one keeps it.
- [ ] With telling by a task he finds nothing of the violation until HR told him (lists, tasks, notices, figures, by an id); his days run from
      the telling, no approval comes before, and nothing is said of a report that waits. Rejected before that, he never hears of it.
- [ ] The task to tell him never rests with himself alone: the owner gets it, or the log says NOBODY_TO_TELL and whoever
      may record on him gets the notice VIOLATION_NOT_TOLD, at once and in the last 7 of the 30 days.
- [ ] A violation keeps the month's wage and the pay items its penalty was worked out from; null for older ones.
- [ ] A severity is printed by its name, never by its code.
- [ ] Tenant isolation of the new table and the permission matrix of the new endpoints.

## Evidence
- Migration 0191, file sha256 `969106986604b972e7d0e8c273358ae5b4b696350588d3deb17e40d5ddca55c1`, signature pending. Applied after 0001 to 0189 to an empty PostgreSQL 17.12; dump and
  restore give the same text; the trigger and the grants were run; the statements of discipline, approvals and tasks prepare as `app_user`.
- Rust has not been compiled or run locally (disk): the first CI run does it.

## Open points
- For the lawyer: a violation counts as an earlier one for at most 180 days (Labour Law Art. 68). Is that the right limit, and does it run
  from the notice to the employee?
- For the lawyer (q1197-8, Labour Law Art. 71): when HR tells the employee, the system keeps only the word of HR that he was told, by whom and
  when, and sends no written notice. Is that enough, or must a written notice be given and kept?
- For the web (q1197-6): texts in both languages for the task `tasks.auto.violation_tell` and the notice VIOLATION_NOT_TOLD.
- q0327-1: decided by claude-orch: expiry does not cancel an approved penalty; the contract says so.
- q0327-2, q0327-3: closed (the owner gets the task, else NOBODY_TO_TELL; names instead of codes on paper and in request names).
- Review by reading at 73f55dbd9 (approved): q1197-1 to q1197-5 and q1197-7 done in the commit after it (probe of the key of who told him, late events,
  telling after the decision, figures of the task report, a role only he holds, the notice). 0191 did not change.
- q0327-4: rollout: see 0191 in `backend/migrations/AREA.md`.

## Web part (claude-web, branch `task/T-0327-violations-web`, reviewer: not the owner)
- Locks: `web/src/modules/discipline/**`, `web/src/mocks/{discipline*,meHandlers,settingsHandlers,conditionFactsMock}.ts`, small additions in
  `web/src/modules/{approvals,notifications,settings}/**`, `packages/i18n/locales/**`.
- Done: state, tab and count "expired", the day until which one counts, counts per category; number and reporter in the employee's file;
  the severities as a view of the table page (add, rename in both languages, order, switch off); reason per rule in the rule, in recording
  and in reporting; the two settings with their legal reason; telling: state of the case, question before it is recorded, the refusals
  of the server in that question, "nobody has the task", the refusal of an approval before it; words of the task, its event, the notice
  VIOLATION_NOT_TOLD and the facts.
- The texts of the setting and of the question say that the system keeps only who recorded the telling and when, and that the company
  keeps the written proof itself. They do not say that this is a written charge (open with the lawyer, q1197-8).
- Not built: names of the pay items in the wage a penalty was worked out from (`base_items`); the page shows the amount only.

### Evidence (web)
- Full web suite: 6458 passed, 1 failed (the list of settings links in `paySettings.test.tsx` did not know the new link). The link was added
  to that list, then 37 files with 727 tests (discipline, settings, notifications, approvals, pay settings) passed. The full suite was not
  run a second time. Typecheck and eslint on the changed files clean; i18n 37 passed.
- Pictures in Arabic at 1440 and 390 against mock data: no sideways overflow, no errors in the console.
- Not checked: build and the size of the route table (disk short), a real server, CI, English pictures.
- Rows left: cancelling or changing a decided one, and the layout of the case page.

### Repairs after the review of the web part (#1204, q1204-1 to -8)
- -1: only who may record it is asked to tell him; everybody else reads that HR still has to; after the last day, that only cancelling or
  rejecting is left. -2: the event is "told of the violation" in both languages. -3: a rule that is not known is not said to do without words.
- -4: the severities are read once for the list of requests. -5: the printed paper says from when his days count.
- -6: a later page of the log that fails is said, with a retry, and its rows read "Not loaded". -7: the rule has its own sentence when the
  severities cannot be read. -8: the unused words are gone; the names of the severities in a condition come from the server.
- Checked after the repairs: full web suite 6463 passed, typecheck, eslint on the changed files, i18n. Pictures were not taken again.
- Later: q1204-9 (no button after the last day), q1204-10 (a violation that the log does not hold reads "Unknown"), the month of a deduction
  in words on the case and on the employee's page, and a name that is used already is said at its field.
