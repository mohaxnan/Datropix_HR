# T-0199 — From an approved request to closed tasks: task types, results, conditions, next step

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` area 7 |
| Deliverable | The three worked examples below, each from event to closed task, set up by HR without us |
| Rows closed | Slice 1 with its screen: R17, T5, T7, T8 (file: slice 5), T9, T12, T19. Slice 2: T6, J1. Slice 3: T11. Slice 4: T10, T13. List: private repo, `ai-workspace/plans/2026-12-16_gap-coverage.md` |
| Role | claude-backend (server) → claude-web (screens, section 8) |
| Owner | claude-backend |
| Status | REVIEW (slice 1; all web steps in one head, PR #458) |
| Priority | P0 (Owner, 2026-12-16: tasks are too weak) |
| Depends on | T-0148 A1 + A2 (merged) · T-0147 request designer (merged) · migrations 0041 (on main), 0042 (#415), 0043 (T-0198d) and 0044 (T-0170) on main before the gapless-number test of this PR can be green |
| Reviewer | claude-qa (fast lane) + claude-db (migration 0045) + claude-security (who may read a result) |
| Branch | task/T-0199-workflow |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / — |

## Goal
HR decides, for each request type and without a developer: when it is approved, which tasks open, for whom, under which
condition; what each task must give back, and to whom; and which task opens next according to the value given back.

In the Owner's words (his meaning): a task can return something or nothing, and to somebody. When it is closed with a
certain value, the next step opens for a certain person according to that value. Permissions as a whole come later.

---

## 1. End result in the hand of the user
Names are roles, not people. "Opens" means: the person is notified and the task is in his list.

### Example A — a leave is approved
HR sets on the request type **Leave**, tab "After approval":

| Step | Task | For | When | Gives back |
|------|------|-----|------|------------|
| 1 | Is a replacement needed? | direct manager of the employee | always; due in 1 day | `Replacement needed?` yes / no · `Note` text |
| 2 | Arrange the replacement | role HR officer | after step 1, if the answer is **yes** | `Replacement starts on` date |
| 3 | Pay the leave in advance | role HR admin | only if the leave is **10 days or more** | `Amount paid` amount · told to: the employee |

What happens:
1. The last approver approves a leave of 12 days. Tasks 1 and 3 open at once. A leave of 3 days opens only task 1.
2. The manager closes task 1. He cannot close it without the required answer. He answers **yes**.
3. Task 2 opens for HR, and shows the manager's answer and note. Had he answered **no**, nothing opens, and the log says
   "condition not met".
4. HR admin closes task 3 with the amount. The employee is told, and opens the task read-only: he sees the amount.
5. All three are closed. The log of the rule shows one line for each step and why.

### Example B — a custody request is approved
"Custody request" is today a type the company makes itself, with a field `Item type` (laptop / vehicle / phone).

| Step | Task | For | When | Gives back |
|------|------|-----|------|------------|
| 1 | Is the item in stock? | role HR officer | always | `Available?` in stock / must be bought |
| 2 | Hand the item over | a person chosen by name | after 1, if **in stock** | `Serial number` text · `Handed over on` date · told to: the employee |
| 3 | Buy the item | role HR admin | after 1, if **must be bought** | `Price` amount · `Expected on` date |
| 4 | Hand the item over | a person chosen by name | after 3, always | as step 2 |
| 5 | Check the driving licence | role HR officer | only if `Item type` is **vehicle** | `Valid until` date |

Slice 3 closes step 2 by the custody record itself (handed over and acknowledged) in place of the person's word.

### Example C — a new employee is added
Event "employee added", needs slice 2 (nobody publishes this event today).

| Step | Task | For | When | Gives back |
|------|------|-----|------|------------|
| 1 | Prepare desk and device | role | always; due in 3 days | checklist · `Device number` text |
| 2 | Create the accounts | a person by name | always | `Work email` text · told to: the direct manager |
| 3 | Register with social insurance | role HR officer | always | `Registered on` date |
| 4 | Welcome meeting | direct manager | after step 2 | nothing |

Where the new employee has no manager yet, step 4 goes to the HR admin role, and the log says so.

---

## 2. What exists today (main `cf5be8b9`)
| Piece | State | Evidence |
|-------|-------|----------|
| Rule: event + condition + up to 20 task lines | Works for approved requests | `backend/crates/tasks/src/rules.rs`, `engine.rs::on_request_approved` |
| Events that fire | 2 of 13: `REQUEST_APPROVED` (every type) and `LEAVE_APPROVED`. The other 11 are `available: false` | `rules.rs` `CATALOG` |
| Loan paid out, loan completed | Published under their own names, but no task rule listens | `loans/src/notices.rs::publish` |
| Condition of a rule | Company entity, unit, request type, minimum amount. **No question about the request's own data** | `model.rs` `TaskRuleCondition`, `engine.rs::matches` |
| Condition language | Exists and is safe (no code runs): all / any / 10 operators on request and employee data. Used by approval paths only | `approvals/src/condition.rs` |
| Form fields with validation | Exist: text, number, amount, date, period, choice, yes/no. Used by request forms only | `approvals/src/form.rs` |
| Assignee of a line | Person by name, role, direct manager, the employee himself, last approver | `model.rs` `TaskAssigneeKind`, `engine.rs::resolve_assignee` |
| Task closes by | the record's state, a full checklist, or the person's word | `model.rs` `TaskProofMode` |
| Source refused or cancelled | Its open automatic tasks are cancelled and the people told | `engine.rs::cancel_source` |
| Overdue | Reminders and escalation to a role | `tasks/src/daily.rs` |
| Same event delivered twice | Creates nothing the second time | migration 0035, index `tasks_rule_source` |
| "After approval" on the request type | Only who is told. Rules cannot be reached from there | `approvals/src/config.rs` `AfterApproval`, `AfterTab.tsx` |
| Screens for rules and templates | **None.** The server has them since T-0148 A2; W2 was never built | no rules page under `web/src/modules/tasks/` |

So the Owner is right: today approving a request opens nothing that he can see or change.

## 3. What is missing
1. A task cannot give anything back.
2. A closed task opens nothing. Lines of a rule all open at once.
3. No condition on the request's data or on an answer.
4. Nobody receives a result.
5. Nothing shows what a rule did, or why it did nothing.
6. No screen to set any of this up.
7. Only approved requests start a rule: no joining, leaving, custody, payroll, documents.
8. The next step cannot be an approval, only a task.
9. A task of a person who left stays with him.

---

## 4. Design
**Extend the rule engine and reuse the approval engine's parts.** No second engine, no new stack, no new library.

### 4.1 One rule is a small plan
A rule keeps its event and gets more out of each line:

| On a line | Meaning |
|-----------|---------|
| `after: {line}` | Opens when that earlier line's task is closed as done. Without it: opens with the event |
| `condition` | Must be true at that moment, else the line is skipped. Asks about `request.*`, `employee.*` and, with `after`, `result.*` |
| `result_fields` | What the task must give back: the same fields as a request form |
| `result_to` | Who is told and may read the result: employee, his manager, requester, last approver, a role, a person |

**Yes / no branches** are two lines after the same line with opposite conditions. No special "branch" object.

**Where it is configured:** a rule with event `REQUEST_APPROVED` whose condition names the request type. The tab "After
approval" of that type is one window on these rules (`GET /v1/task-rules?request_type_code=…`). One truth, two doors.

**Task types** the company defines are the task templates that exist, now with result fields. A line uses a type or
defines its fields directly.

### 4.2 Data model (migration 0045)
| Table | Change |
|-------|--------|
| `task_templates` | + `result_fields` |
| `tasks` | + `result_fields` (frozen at creation), `result`, `result_facts` (the codes and numbers conditions read), `result_receiver_ids` |
| `task_rule_runs` (new) | One row for each rule and event: matched or not and why, and the **plan as it was** that day |
| `task_rule_steps` (new) | One row for each line decided: opened (which task) or skipped (why) |

Both new tables belong to the company (RLS, `tenant_id`, composite keys), and the application can only add rows.

### 4.3 How it runs
1. `request.approved` → for every enabled rule: write the run with its plan, decide the lines that have no `after`.
2. A person closes a task: the answers are checked, saved, and `task.closed` goes out **in the same transaction**.
3. `task.closed` → tell the receivers, then decide the lines that come after this one, from the run's own plan.

Editing a rule never changes what is already running: a run keeps its plan, as a request keeps its approval path.

---

## 5. Hard cases
| Case | What happens | Slice |
|------|--------------|-------|
| **Request refused** | No `request.approved`, so nothing opens. Open automatic tasks of that request are cancelled (today) | works |
| **The person cannot or will not do the task** | Slice 1: model it as an answer ("not possible") with its own next line. Slice 4: a "refuse with a reason" button and `after … if refused` | 1, 4 |
| **Task cancelled by a manager** | What comes after it does not open. The log shows "not reached" | 1 |
| **Overdue** | Reminder, then the escalation role (today). "If late by N days, open this / hand over to" | today, 4 |
| **Person left** — before the task opens | Goes to the HR admin role, and the log says so | 1 |
| **Person left** — task already open | The hourly job moves it to the HR admin role and tells them | 4 |
| **No manager** | As "left": HR admin role, with a note in the log | 1 |
| **Loop** | Impossible inside a rule: a line may only come after a line **above** it, and each line opens at most once in a run. Closing a task starts no other rule. When a later slice lets a step create a request, the chain of runs gets a depth limit | 1, 5 |
| **Request cancelled after a task closed, before the next opens** | What comes after does not open: `SOURCE_CANCELLED` in the log | 1 |
| **Same event twice** | One run for each rule and event; nothing doubles | 1 |
| **Reopening a task whose next step exists** | Refused (409 `NOT_REOPENABLE`), see D3 | 1 |
| **Rule edited or switched off while tasks are open** | The run goes on with its own plan | 1 |
| **Two people close at once** | The second gets 409 (row lock, today) | today |

### The log: what each rule did and why
`GET /v1/task-rule-runs`: for each event and rule, matched or not (and the part that did not match), then each step:
`OPENED` (task number and state) · `CONDITION_FALSE` · `NO_ASSIGNEE` · `NO_RECORD` · `NOT_SUPPORTED` · `WAITING`
(for the step before) · `NOT_REACHED` · `SOURCE_CANCELLED` (the request is no longer approved). A step given to the HR admin role because nobody fitted has the note
`ASSIGNEE_FALLBACK`. The log shows no answers and no names: to read those, one opens the task, with its own rules.

### Who may read a result
The doer, who may already read the task, the doer of a later step in the same run, and the receivers. A receiver who is
nothing else to the task sees number, title, state, times, who closed it and the result. Everything else is empty or the same
for every task, and the answer says so (`result_only`). The list "Told to me" shows the same cut rows to everybody, the notice
carries the task number only. One thing to know when writing a step: a title with `{employee}` shows the name to the receiver.
Answers never go into logs, notices, audit values, exports or job payloads.

---

## 6. Slices (each usable alone)
| # | Slice | Ends in | Needs |
|---|-------|---------|-------|
| **1** | **Request → tasks → result → next task** (this PR) + screen (section 8) | Examples A and B | — |
| 2 | More events: employee added, leaving, probation ending, document expiring, request sent, request refused | Example C | T-0148 A3 is merged into this slice, not built twice |
| 3 | Tasks closed by the record: custody handed over / returned, loan paid out, letter issued, payroll run locked | Example B step 2 by proof | T-0154 |
| 4 | Refuse with a reason · late by N days · open tasks of a person who left · try a rule without writing | Hard cases | 1 |
| 5 | Other actions as next step: send an approval request, notice to a group; person chosen in an earlier answer; file as a result | "Next approval" | T-0111 for files, T-0173 for email, T-0172 for groups |

Order proposed: 1 → its screen → 2 → 4 → 3 → 5. The Owner tries slice 1 before slice 2 starts (STATUS #35).

## 7. Policies the sources leave open
Built with the recommendation, each is small to change. Decisions for claude-orch or the Owner.

| # | Question | Options | Recommended, and built in slice 1 |
|---|----------|---------|-----------------------------------|
| D1 | Is the request "approved" while its tasks are open? | a) approved at once, tasks shown beside it · b) a new state "being carried out" until the tasks close | **a**. Leave balance, loan and payroll already act on "approved"; b changes all of them. Show "2 of 3 tasks done" beside the request |
| D2 | A task is cancelled by a manager: go on? | a) stop there · b) go on as if done | **a**. A cancelled task gave no answer to decide on |
| D3 | A wrong answer, and the next task is already open | a) no reopening; cancel the next task and open a manual one · b) reopening cancels what came after it | **a** now, b in slice 4 if people ask. b can undo work already done |
| D4 | A record task closed by hand "without proof" (a right of HR admin, with a reason) | a) the plan goes on · b) it stops | **a**. The override exists to let work go on; the mark stays |
| D5 | Nobody fits (no manager, person left) | a) HR admin role · b) skip the step · c) the rule's own fallback person | **a**, noted in the log. c can come with slice 4 |
| D6 | May the employee read a result? | a) only if HR chose him in `result_to` · b) always | **a** |
| D7 | Who may set this up? | a) the right `tasks.rule.manage` (HR admin today) · b) whoever may edit request types | **a** until the permissions work (T-0181) |
| D8 | Who sees "2 of 3 tasks done" on an approved request? | a) HR only, from the log · b) also the requester and the approvers, the two numbers only | **b**, decided by claude-orch 2026-12-16: `GET /v1/task-progress?request_id=` gives `{done, total}`, nothing else. Built on branch `task/T-0199-progress` (stacked) |

---

## 8. What claude-web must build (slice 1)
Contract: `contracts/openapi.yaml`, tag `tasks`. All new fields are optional in answers: the screens of today keep working,
**but a task with required answers cannot be closed by the present "Done" button (422 `result.f1` REQUIRED)**. Until the
screen exists, nobody should add result fields on the demo.

1. **Task page: answer and close.** When `result_fields` is there, "Done" opens the form (reuse `RequestFormFields.tsx`:
   same field type). Send `POST /v1/tasks/{id}/done` `{version, result: {f1: …}}`. Errors come on `result.f1`. Amounts in
   halalas, numbers in units of 10^-decimals, as in request forms. On the board, moving to "Done" opens the same form
   (`TaskListItem.asks_result`).
2. **Task page: show.** `result` of a closed task, read-only. After a reopening it is the earlier answer: prefill with it.
   `previous_results`: a box "From the earlier steps" above the work.
3. **Request designer, tab "After approval": tasks.** List, add, edit, switch off. Read
   `GET /v1/task-rules?request_type_code={code}`. A rule whose `condition.request_type_codes` is empty applies to all
   types: show it, marked "for all requests". Save a new one with `event_code: REQUEST_APPROVED` and
   `condition.request_type_codes: [code]`.
   For each step: title · for whom (`GET /v1/tasks/assignees`) · due in N days · opens (with the approval / after step N) ·
   condition · asks for (reuse `FieldEditor.tsx`) · result goes to.
   - `after.line` is the index in `lines`, from 0, and must point upwards: when a step is moved or removed, correct it.
   - Give new result fields the keys `f1`, `f2` … and options `o1`, `o2` … so that a condition in the same save can name them.
   - Conditions: reuse `conditionInputs.tsx`; a third source `result.{key}` with the fields of the step before. A `DATE`
     answer is compared as days from the day of closing.
4. **The log.** `GET /v1/task-rule-runs?rule_id=` on a rule, and `?source_ref={request id}` on the request page for HR:
   a list of steps with state and reason in words, and above it "2 of 3 tasks done" (`OPENED` steps whose `task_state` is `DONE`,
   of all `OPENED` steps). The requester and the approvers read the same two numbers from `GET /v1/task-progress?request_id=` (D8); show nothing when
   `total` is 0.
5. **List "Told to me"**: `GET /v1/tasks?view=RECEIVED&include_closed=true`.  Rows carry `result_only: true`; with this view the filters on hidden facts are refused (`NOT_ALLOWED`), `q` finds title and number only.
6. Texts in Arabic and English for the codes: step outcomes (section 5), `ASSIGNEE_FALLBACK`, assignee `REQUESTER`, and the
   error codes `NOT_ABOVE`, `UNKNOWN_FIELD`, `NOT_ALLOWED`, `RESULT_NOT_ALLOWED` (a condition asks about a result without
   `after`), `TOO_LARGE`, `TOO_MANY`.
   The page where HR writes task templates is in T-0209 slice 1; until then a step asks for its fields directly.
7. Mocks for the above. Loading, empty, error and refused states; phone width; Arabic right to left.

## 9. Files / areas locked
- `backend/migrations/0045_task_results_and_runs.sql` (number given by claude-orch) + `AREA.md` row
- `backend/crates/tasks/**`
- `backend/crates/approvals/src/{condition,requests,designer}.rs` (a third condition source; the request's data for a rule; one check made public)
- `backend/bins/api/src/routes/tasks.rs`, `routes.rs` (one route) · `backend/bins/worker/src/main.rs` (one subscription) · `backend/bins/api/tests/permission_matrix.rs` (row)
- `contracts/openapi.yaml`, `packages/api-client/src/**` (generated)
- registries: `backend/crates/db/tests/common/mod.rs`, `tests/isolation/src/**`, `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`

## 10. Acceptance criteria (slice 1, server)
- [x] An approved request of **any** built-in type opens the tasks configured on that type; a type that is not named opens none.
- [x] Line conditions on the request's data are respected (12-day leave opens the step, 3-day leave does not).
- [x] Closing without a required answer, or with a wrong one, is refused and changes nothing.
- [x] The answer decides which next task opens, and for whom; only one of two opposite branches opens.
- [x] The next doer sees the earlier answer; the receiver sees the result and nothing more; another employee gets 404.
- [x] The same event twice, or a rule edited in between, changes nothing in a running plan.
- [x] The log says what happened and why, and only `tasks.rule.manage` reads it.
- [x] Another company reads none of it (isolation rows for both new tables).
- [x] Contract = server, client regenerated, web still type-checks.

## Evidence (filled by owner before moving to review/)
PR #438. Full CI result: run 49740083994, every job green. It is the code of this branch on the throwaway branch
`ci/T-0199-full-3`, where only the migration file has another number (0042 in place of 0045), because the gapless-number test is
red until 0042, 0043 and 0044 are on main and stops the tests after it. Nothing was compiled or run on the computer itself.

| Criterion | Proof |
|-----------|-------|
| 1 | `workflow_db.rs` `any_request_type_opens_its_own_tasks_and_an_unnamed_type_opens_none`: leave, loan, letter, custody and a company type. The requests are rows with the event, not sent through each module's own screens |
| 2 to 4, 6 | `the_answer_of_a_task_decides_which_task_opens_next_and_for_whom` |
| 5 | `a_receiver_reads_the_result_and_nothing_more_and_nobody_else_reads_it`, and the earlier answer in the test above |
| 7 | the same two tests, `a_cancelled_task_or_request_stops_the_plan_and_a_missing_manager_falls_back`, permission matrix row |
| 8 | isolation suite (both tables, three foreign keys), and a second company in the receiver test |
| 9 | jobs `contract` and `node` |

Not tested: a browser (there is no screen) · the running demo · the speed with many runs · a task that a second person closes at
the same moment as the rule job runs (the row lock and the unique keys are there; the races of two closings are tested, see the follow-up below).

## Server follow-up (branch `task/T-0199-progress`, stacked on #438, merged in the same push)
| What | Proof in `workflow_db.rs` |
|------|------|
| D8: `GET /v1/task-progress` | `the_requester_and_the_approvers_see_two_numbers_and_nobody_else_does` |
| Two closings at the same moment, and the closing delivered twice to two workers: one answer kept, next step opens once | `two_closings_at_the_same_moment_open_the_next_step_once` (both really wait at the same database lock) |
| T0199-W5: a receiver got assignee, employee, priority and due date in the list. Also found: the task itself gave employee, due date, priority and proof, the notice gave employee and due date, and the search found a task by the employee's name. All closed; filters on hidden facts are refused | `the_whole_answer_to_a_receiver_holds_the_result_and_nothing_about_the_task` compares the whole row, task and notice |
| T0199-W1: `result_only` on the task and on the rows | the same test |
| T0199-W2: the rules of a type include those of its module's own event | `the_rules_of_a_request_type_include_those_of_its_own_event` |
| T0199-W3: a `request.*` name that no chosen type carries is refused when the rule is saved (`lines[i].condition` UNKNOWN_FIELD). A company type without a form takes free names, so there nothing can be refused | `a_plan_that_cannot_work_is_refused_with_the_place_of_the_mistake`; the list of names is held against real requests in `permission_matrix.rs` |

Full CI with main and #454, migration numbered 0044 there: [run 49856248553](https://github.com/mohaxnan/Datropix_HR/actions/runs/49856248553), all jobs green.

No export of tasks exists; comments, timeline, actions and checklist answer 404 to a receiver.
Not built, for later: **T0199-W4** the server names the data a request type carries (the list now exists in
`approvals/src/request_names.rs`, the web still has its own `FACTS`) · **T0199-W6** a count for "Told to me" in the summary.

## Web evidence (claude-web, section 8)
**PR 1 of 3: points 1 and 2** (branch `task/T-0199w-answers`, stacked on #449 with this card's branch merged in).

| What | Where, and the test in `web/src/modules/tasks/answers.test.tsx` |
|------|------|
| "Done" opens the form; missing answer refused on the screen; refusal of the server shown at its field | `TaskAnswers.tsx` `AnswerDialog` · tests 1, 2 |
| Task changed meanwhile: new state read, typed answers kept | test 3 |
| Earlier answers filled in after a reopening | test 4 |
| Checklist not complete: no "Done" button, a sentence says why | test 5 |
| Result of a closed task, box "From the earlier steps" | tests 1, 6 |
| A told person sees the result and nothing else | test 6 |
| Board: same form, also for a card that was moved before; not the assignee: a sentence | tests 7, 8 |

Checked: types, lint, web tests of tasks (47), i18n (32). Looked at with mock data: Arabic on a desktop and a phone. Not checked: the
real server, English screens, screen reader, dark theme.

Open with the server:
- T0199-W1: the answer of `GET /v1/tasks/{id}` does not say that the caller is only told the result. The web recognizes it by "no
  assignee and no role". A field (for example `relation`) would be safer. **Closed**, see "The three steps joined".

**PR 2 of 3: the steps after the approval** (branch `task/T-0199w-after-approval`, stacked on PR 1).

| What | Where, and the test in `web/src/modules/tasks/admin/path.test.tsx` |
|------|------|
| The Owner's example, from the tab "After approval" to the body that is sent | `RuleDialog.tsx`, `LineFields.tsx` · test 1 |
| The rule as a path: under each step what opens when it is done; no key or code | `RulePath.tsx` · tests 1, 2 |
| Condition on the request (its module's data and its form) or on the answers of the step before | `conditionSources.ts`, `ConditionFields.tsx` · tests 1, 2 |
| A removed question empties the condition that used it, and the save asks for it | `reconcile` in `ruleModel.ts` · test 3 |
| Moving and removing steps keeps "opens after" right | test 4 |
| A refusal of the server inside a closed step opens that step | test 5 |
| A condition on what the chosen requests do not carry is refused on the screen | `validateRule` · last group |

Checked: types, lint, the two test files of the rules (16 tests), i18n, the approvals tests. One approvals test ("builds an approval path")
ran over its 5 seconds in the full file on a PC short of memory and passed alone. Looked at with mock data: Arabic, desktop and phone.
Not checked: the real server, English screens, screen reader, dark theme.

Open with the server:
- T0199-W2: `GET /v1/task-rules?request_type_code=` leaves out `LEAVE_APPROVED` rules without named types, although they fire. The web
  reads all rules and filters itself. **Closed.**
- T0199-W3: a rule line with an unknown `request.*` name is saved and is then never true. The web checks it, other clients do not.
  **Closed.**
- T0199-W4: the data a request type carries (`request.days` and so on) is a list in the web (`FACTS`). The server should name it.

**PR 3 of 3: points 4 and 5** (branch `task/T-0199w-log`, stacked on PR 2).

| What | Where, and the test in `web/src/modules/tasks/admin/log.test.tsx` |
|------|------|
| On the request, for `tasks.rule.manage` only: "Tasks done: 1 of 2", each step with its task, or why it did not open | `RunLog.tsx` `RequestRuns` · tests 1, 2 |
| On each rule, button "Log": every request it looked at, with the reason in words | `RuleLogDrawer` · test 3 |
| List "Results sent to me": done tasks to read, without board, filters or bulk actions | `TasksPage.tsx` · test 4 |
| Mock: an approval starts the rules, closing a task opens what comes after it | `web/src/mocks/taskRunsMock.ts` |

Checked: types, lint, web tests of tasks (59, one file at a time), i18n (32). Looked at with mock data, Arabic:
request page (desktop, phone), rule log and list (desktop).
Not checked: the real server, English screens, screen reader, dark theme.

Open with the server:
- T0199-W5: `GET /v1/tasks?view=RECEIVED` gives the whole row (assignee, employee, priority, due date, checklist count), although the
  task itself hides these from a receiver. The web does not show them, but the answer carries them. **Closed.**
- T0199-W6: the summary has no count for this list, so its tab shows none.

**The three steps joined** (PR #458 alone, on the server of PR #470; it contains #453 and #456).

| The server now gives | What the web does with it |
|------|------|
| `result_only` on a task | The only sign for the short page; the guess "no assignee and no role" is gone · `answers.test.tsx` |
| Cut rows in `view=RECEIVED` | The list also drops the column "Source", which would show a constant · `log.test.tsx` |
| `GET /v1/task-progress` | "Tasks done: 1 of 2" on the request, now also for its requester and approvers. Nothing at 0 tasks or 403, a sentence when it fails. The web's own count stays only in the log of a rule · `log.test.tsx` |
| `GET /v1/task-rules?request_type_code=` | The tab "After approval" asks for its type; the web's own filter is gone. After a save it asks again, as the edit may take the type away · `rules.test.tsx` |
| `UNKNOWN_FIELD` for a `request.*` name | The text of this refusal now fits a request name too |

The mock answers the same way: cut rows and task, 422 for other filters in RECEIVED, the two numbers, the rules of a type.

Checked: types, lint, web tests of tasks one file at a time (answers 9, log 7, rules 9, path 8, tasks 13), i18n (32). Not checked: the real
server, the screens by eye after this change, a screen reader, the full web suite (CI).
Open: T0199-W4, T0199-W6.

## Log
- 2026-12-16 claude-backend: card written from the Owner's feedback, the private reference notes and the code at `cf5be8b9`.
  Slice 1 (server) started.
- 2026-12-16 claude-backend: slice 1 built, to review.
- 2026-12-16 claude-web: web PR 1 (answer form, result, earlier answers) to review. Next: the tab "After approval".
- 2026-12-16 claude-web: web PR 2 (steps after the approval) to review. Next: log and "Told to me".
- 2026-12-16 claude-web: web PR 3 (log, results sent to me) to review. The web part of slice 1 is complete.
- 2026-12-16 claude-backend: server follow-up (D8, race test, T0199-W1, W2, W3, W5) on `task/T-0199-progress`.
- 2026-12-16 claude-qa: slice 1 server (#438 @4c24e587) and its follow-up (#469 @d0995d76, migration 0045 blob 64090b54 =
  claude-db sign-off) reached main with the integration branch #470 (fast lane APPROVE; local --no-ff, noreply). The RECEIVED
  fix of #469 (filters refused, rows cut, no name search) is in the merged tree unchanged. Card stays in review for the web parts
  (#453, #456, #458).
- 2026-12-16 claude-web: the three web steps joined in PR #458 and moved to the new answers of the server.
- 2026-12-16 claude-qa: web PR #458 @3b35ca5d (contains #453, #456) reviewed against `contracts/openapi.yaml` (fast lane APPROVE,
  no blocker) and merged to main locally (--no-ff, noreply). Checked: `result_only` page and RECEIVED rows show no employee, due
  date, priority, source or record link; closing sends the answers once with `version` (STATE_CHANGED re-reads, typed answers kept);
  `/v1/task-progress` shows the server's numbers, nothing on 403 or 0; a rule edit keeps `...stored`, complex conditions raw and the
  four rule-condition fields; Arabic texts. CI ci-gate green on the head. Not checked by QA: local test run (no node_modules in the
  review worktree), real server, screens by eye. Web of slice 1 complete; card stays in review for slices 2-5. Review:
  `reports/reviews/2026-12-16_claude-qa_PR-458.md`.
