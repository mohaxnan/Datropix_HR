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
   A skip passes the step like an approval, so the owning module's decide guards are asked first (as for a person, with
   the true `last_step`); refused → HR admin (else OWNER), history reason `auto_held`, audit row
   `approvals.request.timeout_rule_held`, and the timeout runs again from then. A guard that FAILS (server error) is not a
   refusal: the error goes back and the job retries (T-0236, s567-1).
   REASSIGN (T-0236): the step's `reassign_to_membership_id` takes it after `sla_days`; a party of the request, someone
   who left, or the holder himself → ESCALATE. Refused on save without its employee, with `sla_days` 0, or with the
   employee named on another choice (`ONLY_FOR_REASSIGN`, so never with a skip).
5. Terminal states publish `request.approved` / `request.rejected` / `request.cancelled` through the outbox in the
   same transaction; the owning module (payload `module`, `entity_ref`) applies the effect. A return publishes
   `request.returned`; only payroll subscribes to it.

**All requests** (`overview`, T-0206): every request the reader may see, with whom it waits for and since when. Reach =
`approvals.request.read` on the person the request is about, asked per person with the rule of `requests::get`; rows, total,
search and the Excel file (`reports::all_requests`) share one condition. Rows carry no facts. On the request itself the
amounts of payroll, end of service, loans and penalties need the module's read right when the reader is no party
(`money::pay_facts`, read from the kind's descriptor): a new amount in a built-in type must be listed there, a unit test
fails otherwise.

**What a condition may read** (`fact_catalog`, T-0236 slice 6): one typed list for the designer's pickers
(`GET /v1/approvals/request-types/{id}/condition-facts`, `designer::condition_facts`) and for the check when a path is saved.
`employee.*` = legal entity, org unit, work location, position, direct manager, contract type, months of service, in
probation (what an employee group reads, by the same rules, through `OrgDirectory::facts` on the day the path is chosen);
`request.*` of a built-in type = its module's facts with their types (number, amount, share, yes/no, code, reference, date,
month, time, text) and the operators that fit; of a company type = its form fields (checked at publish, as before).
Three employee facts are lists (REFERENCE_LIST, T-0236 slice 6 A2b): `group_ids` (the groups he is in, answered by the
groups' resolver for the groups the candidate paths name, `fact_catalog::employee_facts`), `org_unit_ids` (his unit and
each unit above it) and `manager_ids_above` (the line above him); a list is asked with `has_any` / `has_none` and a list
of ids. The two org lists are whole, so they also take `is_set` / `is_not_set` (not empty / empty); `group_ids` does
not: only the named groups are read, so "in no group at all" would hold for everybody (`FactDef::operators`). A group named in a path must exist (`condition` GROUP_NOT_FOUND), needs the right to
read groups, and is a use of the group (`config::types_with_path_on_group`): it is not deleted while the path names it.
Refused on save: `condition….field` UNKNOWN_FACT, `….op` NOT_FOR_THIS_FACT, `….value` INVALID_VALUE. A path saved before
the catalogue keeps its condition while it is sent back unchanged (reorder, rename, switch off); it never matched a fact
nobody carries and still does not. Rollback: an older release reads every condition the catalogue accepts.

**One place per request kind** (`kinds`, T-0234): `REQUEST_KINDS` holds one descriptor per built-in kind: code, module,
money, pay facts, share fact, condition facts, task record type, task event, decision job. `money`, `request_names`, the
tasks catalog and engine, and the worker's decision subscriptions read it; none has a list of its own. The list lives here
because the modules depend on this crate; the worker test `every_kind_is_the_one_its_module_wires` holds it against each
module's `BuiltinType` and `DECISION_JOB`.

**Reminder** (`remind`, T-0206): APPROVAL_REMINDER to whoever may decide now, by a press (`approvals.request.read` in reach) or by
the daily scan (`today::notify`) `approvals.remind_before_days` before the limit of the step, once per approver. At most one a Saudi
day for a request; the notices already written are the record for that limit. Each reminder is also a REMIND line of the history on the
step that waits (T-0236 slice 6 A3): who pressed, or nobody for the scan. It is no part in the request: readers of the history that ask
"who took part" or "since when does it wait" leave REMIND out.

**What the reader may do** (`requests::get`): `can_decide`, `can_return`, `can_cancel`, `can_resubmit`, `can_remind`, `can_act_for`. They
ask the same questions as the services, so what is not offered is refused; a module's rule on an approval (balance, statement window,
consent) is still judged when the decision is sent, with its reason. There is no comment on its own: a comment goes with a decision, a
cancel or a resubmit.

**Who may decide and not approve** (q1092-3). `can_decide`: the step is his. `can_approve`: he may also approve it. When not,
`request.approve_refusal` says why and how it goes on, and he may still reject it or send it back. The same guards answer the decision,
the request and the reminders. The list of what waits for somebody asks only guards that judge people (`DecideGuard::judges_people`).
A reminder goes to those who can approve; when nobody can, to all of them.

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

**Who may submit by employee group** (T-0172): `Audience.group_ids` (≤ 20) is one more AND rule, "member of one of these
groups today", read through `OrgDirectory::group_members` (people's one resolver; default: no group exists, so a group
admits nobody). Saving an audience checks and locks the groups (`OrgDirectory::lock_groups`), so a group cannot be deleted
while it is being put to use; people lists the uses through `config::types_using_group`. An audience without groups is
stored exactly as before (no `group_ids` key). Rollback: an older release cannot read an audience WITH `group_ids`
(`deny_unknown_fields`): take the groups out of those audiences first (`audience ? 'group_ids'`).

**After the approval** (T-0230): a module that can take back what was approved answers through the port `TakenBack` (`taken_back_at`; the status stays
APPROVED). **Notices that ask** for a decision count as read in the transaction that ends the step (`notices::settle`). **A task for a request**
tells its doer only what `task_brief` lists, and a free text only when HR allowed it on the question (`FormField.show_in_tasks`): a new built-in type shows nothing until it is added there.

**Rollback note** (T-0236; s567-3 / orch item s567-2). Steps are stored as JSON in `approval_chains.steps` and copied into
every request (`approval_requests.steps`); `StepSpec` reads them with `deny_unknown_fields` and closed enums. So a release
older than the one that wrote them cannot read:
- before PR #567: `actor` AUTO_APPROVE / AUTO_REJECT, `manager_level` 4–5 (4–5 read, but the older save check refuses them);
- before T-0236 slice 2: `on_timeout` REASSIGN and the field `reassign_to_membership_id`.
Such a row fails to decode in the older release: the request, its type's paths, the designer and the inbox entries that
read it answer 500, and its `approvals.step.timeout` job fails until it gives up. Nothing is lost or changed: rolling
forward again reads everything. Before an app-only rollback, list the rows (claude-db: `steps::text LIKE '%AUTO_APPROVE%'`
etc. in both tables), change those paths in the designer to older kinds and let the open requests finish, or accept that
they wait until the roll-forward. A path condition on `request.on_behalf` is read by an older release, but it never sets
that fact: the leaf is false (`is_not_set` true), so such a path is never chosen there (no error, a different approver).

Must NOT go here: business effects of a request (the owning module applies them on the event), names or free text in
`facts` / conditions / outbox payloads, any eval of expressions, any other workflow technology.
