# approvals — layer 2: the request & approval engine

Change map (entry points, invariants, how to change safely, guarding tests): [AREA.md](AREA.md).

Purpose: one engine every module uses for anything that needs approval (leave, loans, letters, custody …). Spec
`ai-workspace/specs/approvals-engine.md` v1.0 + `ai-workspace/specs/approvals-engine-design-delta.md`. A PostgreSQL
state machine (migration 0016) — no workflow engine (T-0101).

How a request flows:
1. HR configures a **request type** and its **chains** (`config`): priority, a safe **condition** (`condition`: JSON
   `all` / `any` / `{field, op, value}` over `request.*` and `employee.*` facts — no eval) and 1–20 **steps**
   (`chain::StepSpec`: PERSON / ROLE / DIRECT_MANAGER L1–3 / DEPARTMENT_HEAD, SLA days, on-timeout).
2. **Submit** (`requests::submit`): the highest-priority active chain whose condition matches is chosen, its steps are
   COPIED into the request (snapshot), step 1's actor is resolved (requester / subject excluded → HR_ADMIN → OWNER).
   Built-in requests start from their module (T-0188): the module writes its record and the request in one transaction
   (`requests::submit_in`); `requests::submit` (the API) takes company-defined types only and answers 400
   `request_type_code: STARTS_IN_MODULE` for the others.
3. **Decide** (`requests::decide`): APPROVE moves to the next step (or APPROVED after the last), REJECT / RETURN end
   the round. RETURNED → the requester edits facts and **resubmits** (new round, chain chosen again, history kept).
   Request facts come from the record on resubmit: for a built-in type the facts its module sent stay, whatever the body says
   (T-0186). Only a company-defined type takes new facts.
   Exception (T-0185): a returned `payroll_run` is never resubmitted (409 `request_type_code: SENT_FROM_RECORD`); payroll
   reopens the run and sends a NEW request, the returned one stays as history.
4. **Timeouts** (`timeout`, job `approvals.step.timeout`): AUTO_SKIP / ESCALATE / DELEGATE, idempotent by `activation`.
   **Money types** (`money`: payroll, loans, end of service — said by each kind's descriptor in `kinds`; a built-in type
   without a descriptor is refused)
   never reach APPROVED by the clock: AUTO_APPROVE anywhere and AUTO_SKIP / SKIP on the last step are refused on save
   and publish; an older stored path escalates instead, with the audit row `approvals.request.timeout_held` (T-0160).
5. Terminal states publish `request.approved` / `request.rejected` / `request.cancelled` through the outbox in the
   same transaction; the owning module (payload `module`, `entity_ref`) applies the effect. A return publishes
   `request.returned`; only payroll subscribes to it.

**All requests** (`overview`, T-0206): every request the reader may see, with whom it waits for and since when. Reach =
`approvals.request.read` on the person the request is about, asked per person with the rule of `requests::get`; rows, total,
search and the Excel file (`reports::all_requests`) share one condition. Rows carry no facts. On the request itself the
amounts of payroll, end of service, loans and penalties need the module's read right when the reader is no party
(`money::pay_facts`, read from the kind's descriptor): a new amount in a built-in type must be listed there, a unit test
fails otherwise.

**One place per request kind** (`kinds`, T-0234): `REQUEST_KINDS` holds one descriptor per built-in kind: code, module,
money, pay facts, share fact, condition facts, task record type, task event, decision job. `money`, `request_names`, the
tasks catalog and engine, and the worker's decision subscriptions read it; none has a list of its own. The list lives here
because the modules depend on this crate; the worker test `every_kind_is_the_one_its_module_wires` holds it against each
module's `BuiltinType` and `DECISION_JOB`.

**Reminder** (`remind`, T-0206): APPROVAL_REMINDER to whoever may decide now, by a press (`approvals.request.read` in reach) or by
the daily scan (`today::notify`) `approvals.remind_before_days` before the limit of the step, once per approver. At most one a Saudi
day for a request; the notices already written are the record, there is no table or column for it.

**The approver is away** (`stand_in`, T-0206): `hand_over` gives the waiting step to another person, `decide_for` decides it in the
approver's place, both with a reason and the right `approvals.request.act_for` (owner, HR admin). Never on one's own request, never a
second step of the same round for one person (checked when the step is taken and again when he approves; giving a step away counts like
deciding it), and the owning module may
refuse (`StandInGuard`; payroll: whoever prepared the run; without its guard a payroll step cannot be taken over). A role step only
while one person alone could decide it. History: `reason` = handed_over / in_place, the absent one = `on_behalf_of`.

**Files in a form** (T-0208): a company-defined type can have ATTACHMENT fields (required or not, `max_files`). The person
sends the files first as `unsent` (crate `files`) and answers with their ids; submit and resubmit take them over in the
same transaction (`request_files`). Who sees the answers opens the files. Files change only with the answers of a returned
request, and stay with a request that was refused or withdrawn. Built-in types take no file field: their module decides
who opens its papers.

People come through the `org::OrgDirectory` port (this crate may not call `people`). Until the people module exists,
`MembershipDirectory` is used: a subject is a membership, nobody has a manager → manager steps go to HR_ADMIN.

**After the approval** (T-0230): a module that can take back what was approved answers through the port `TakenBack` (`taken_back_at`; the status stays
APPROVED). **Notices that ask** for a decision count as read in the transaction that ends the step (`notices::settle`). **A task for a request**
tells its doer only what `task_brief` lists, and a free text only when HR allowed it on the question (`FormField.show_in_tasks`): a new built-in type shows nothing until it is added there.

Must NOT go here: business effects of a request (the owning module applies them on the event), names or free text in
`facts` / conditions / outbox payloads, any eval of expressions, any other workflow technology.
