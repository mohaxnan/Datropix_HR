# T-0236 — Approval chains and request forms at parity

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) |
| Deliverable | approvals: chain step kinds, per-step automatic decisions, request forms per type |
| Role | claude-backend (slice 1); claude-web (designer screen, request forms) |
| Owner | claude-backend |
| Status | ACTIVE (slice 6 A3: server PR #921 and web PR #942 merged 2026-12-28; what is open: see the slices and the Log) |
| Priority | P1 |
| Depends on | T-0147 (request designer), T-0160 (no automatic money), T-0171 (department head) — all DONE |
| Reviewer | claude-qa (never the owner) |
| Branch | task/T-0236-approvals-parity |
| Created / Started / Done | 2026-12-19 / 2026-12-19 / — |
| Rows closed | approvals step kinds and automatic decisions (slice 1); the rest stays open as listed below |

## Goal
Our approval paths offer every kind of approver and every per-step behaviour the reference product offers (learned
from the private live notes; features only, our own design), and each request type
has a fitting form. Slice 1 (this PR) needs no migration.

## Gap list (step 1)
Columns: what the reference does · what we do today · the smallest change. "Ours beyond" = keep, it is better.

| # | Area | Reference | Ours today | Smallest change | Slice |
|---|------|-----------|------------|-----------------|-------|
| G1 | Manager levels | Line manager levels 1–5 | `DIRECT_MANAGER` levels 1–3 (people reads 10 levels) | `MAX_MANAGER_LEVEL` = 5; a level the line does not reach follows `if_no_actor` (HR admin or skip) | **1 — built** |
| G2 | Per-step action | Each step: send for approval / approve automatically / reject automatically | Only on timeout (`on_timeout` AUTO_SKIP / AUTO_APPROVE) | Two new step kinds `AUTO_APPROVE` / `AUTO_REJECT` (the system decides when the step becomes active) in the step JSON; no new field | **1 — built** |
| G3 | Money guard | (none seen) | Money types never approve by the clock (T-0160) | `AUTO_APPROVE` refused on money types when saved and published; a stored one is held for HR admin (`auto_held`) | **1 — built** |
| G4 | Module rules | (none seen) | A person's decision passes the owning module's decide guards | The system's automatic approval passes the same guards; refused → HR admin (`auto_held`) | **1 — built** (ours beyond) |
| G5 | Skip after N days | Switch "skip after N days without action" (a short bounded range) | `sla_days` 0–90 + `on_timeout` AUTO_SKIP (same timeout job); the last step of a company type escalates instead | none (ours is a superset); designer screen may suggest a short range | — (exists) |
| G6 | Reassign after N days | "Reassign after N days to [named employee]", exclusive with skip | `on_timeout` ESCALATE (next manager → HR admin → owner) or DELEGATE (the assignee's own delegate); exclusive by design (one choice) | New `on_timeout` REASSIGN + `reassign_to_membership_id` in the step JSON (no migration); active-member check on save; never a party | 2 |
| G7 | Other manager kinds | Department, branch, region, main department, business unit, group manager | `DEPARTMENT_HEAD` (nearest head up the unit tree, T-0171) | Main department = top unit of the tree (no migration); branch = work location + manager (migration 0067). Region / business unit / group: **no entity in people** → follow-up G7a below | **3 — built** (main dept, branch); G7a built 2027-01-02 |
| G8 | Named person | Specific employee | `PERSON` | none | — |
| G9 | Role step | No role kind (finance joins as a named person) | `ROLE` (any holder in scope) | none — **ours beyond**, keep | — |
| G10 | Chain order | Ordered list, first matching chain wins, a catch-all at the end | `priority` (highest matching wins) + a chain without condition = fallback | none in the engine; screen: offer "move up / down" over `priority` instead of a number | web |
| G11 | Draft / published chain | Each chain: draft (saved, not running) or published | `active` false/true on each chain + type lifecycle draft/published (T-0147) | none in the engine; screen wording: "draft" for an inactive chain | web |
| G12 | Conditions | Employee criteria, type facts (amount, kind), operators per type; "created by" (who filed it) as a criterion | Safe condition AST on `request.*` / `employee.*` facts, depth 4, 50 leaves | Add the fact "filed on behalf" (requester ≠ subject) as `request.on_behalf` — no migration | 2 |
| G13 | After approval | Notices only (notice / e-mail / announcement) + tasks a person completes | Automatic effects through the outbox (leave, loans, letters …) + `after_approval` tasks/notices (T-0147) | none — **ours beyond**, keep | — |
| G14 | One type inherits another's chain | End of service uses the resignation chain | Each type has its own chains | Not needed now; note | — |
| G15 | Built-in types | A fixed set of system types exists for every company; a company adds its own via a 3-step wizard (name → fields → who may file) | 11 built-in kinds (`kinds.rs`) + 4 starter templates (general HR, expense claim, shift change, training) + designer | Missing built-ins: business trip, travel ticket, exit/re-entry visa, change of personal data, resignation, a request to hand over one's approvals; each its own card with its module | 4 |
| G16 | Company field types | text, number, date, multi-choice, employee picker, attachment | short/long text, number, amount, date, date range, single/multi choice, yes/no, employee, attachment | none — **ours beyond** | — |
| G17 | Request form frame | Person first (filing for someone), then type, then the type's form; reason + attachments always; cancel / back / send | `NewRequestPage` (types for self or on behalf) → module screen or generated form | Check on the screen: reason + attachment on every built-in form | web |
| G18 | Leave form | type, from/to, reason, attachment (when the type wants it), sick-note number only for sick leave, live summary (days, balance taken, pay rate, balance left) | type, dates, live day count (`dayCount`) | Live summary: balance taken / left and pay share; sick-note number field on sick leave | 5 (leave) |
| G19 | Loan form | loan kind, amount, first month, guarantor names (free text), monthly amount OR number of months | amount, number of instalments, first month, note, plan shown as typed | Choice "fixed monthly amount" vs "number of months"; loan kinds; guarantors | 5 (loans) |
| G20 | Letter form | template, addressee (two languages), reason, attachment | letter type, addressee, purpose | Addressee in both languages | 5 (letters) |
| G21 | Short-absence form | kind (late / early / mid-day), date → shows the shift, reason kind, time; monthly allowance card (requests and hours left) | short absence request (T-0230) | Monthly allowance card (left this month) | 5 (time) |
| G22 | Expense form | list of items (name, date, amount, description, attachment), reason | starter template "expense claim" (one amount) | Item list field type | 5 |
| G23 | Punch correction form | date → shift, recorded vs corrected in/out/breaks, reason list, details, attachment; monthly limit and deadline banner | attendance correction (time module) | Check reason list + limit banner on the screen | 5 (time) |

Ours beyond the reference (keep): G4, G9, G13, G16, wider timeout range (G5), DELEGATE on timeout, department head searches up the
tree, nobody decides his own request, a step taken over in the approver's absence (T-0206).

## Slice 1 (this PR, no migration)
- `chain::MAX_MANAGER_LEVEL` 3 → 5; `StepActor::{AutoApprove, AutoReject}` + `is_automatic`; validation: an automatic step
  names nobody, has `sla_days` 0 and no `if_no_actor` (`NOT_FOR_AUTOMATIC_STEP`).
- `engine::first_active` walks the path: AUTO_APPROVE = history APPROVE by the system (`auto_approved`), path goes on, after
  the last step APPROVED; AUTO_REJECT = history REJECT (`auto_rejected`), request REJECTED. Used by submit, resubmit and
  every advance (person's approval, timeout skip). `engine::conclude` = finish + after-approval.
- The system may not approve: money types (also a stored path) and any decide guard of the owning module that refuses now →
  the step goes to HR admin with reason `auto_held`.
- `money::step_problems` refuses `AUTO_APPROVE` on money types (save, create, publish check).
- Designer dry-run lists `auto_approved` / `auto_rejected` / `auto_held`.
- OpenAPI: `StepActor` + 2 values, descriptions; client regenerated. Web keeps working (no exhaustive map over the enum).

## Slice 2 — server (branch task/T-0236-s2-server, no migration)
- Issue 2026-12-19_2330 fixed: a timeout skip (AUTO_SKIP / AUTO_APPROVE on timeout) asks the module's decide guards first
  (`engine::module_allows`, true `last_step`); refused → HR admin (else OWNER), history ESCALATE reason `auto_held`, audit
  `approvals.request.timeout_rule_held`, outcome `Held`, the timeout runs again from then. Money keeps T-0160 (escalate,
  `timeout_held`), tested again.
- G6: `on_timeout` REASSIGN + `reassign_to_membership_id` in the step JSON. Save: required with REASSIGN (`REQUIRED`),
  `sla_days` > 0 (`REQUIRED_FOR_REASSIGN`), named next to any other choice → `ONLY_FOR_REASSIGN` (so never with a skip),
  automatic step → `NOT_FOR_AUTOMATIC_STEP`, unknown / inactive → `NOT_FOUND`; publish check warns `INACTIVE_PERSON`.
  Run time: a party, someone who left, or the holder himself → ESCALATE. Money: allowed (it approves nothing).
- G12: `request.on_behalf` (`condition::selection_facts`) set by the engine at submit, resubmit and dry-run; never stored,
  a fact of that name is overwritten; designer + request-names checks accept it on every type (yes/no only).
- s567-1: a guard that fails with a server error is returned (`is_server_error`), not turned into `auto_held`
  (submit onto an automatic step and the timeout alike; the job retries).
- s567-2 (backlog s567-3): rollback note in `backend/crates/approvals/README.md`.
- OpenAPI: `OnTimeout` + REASSIGN, `StepSpec.reassign_to_membership_id`, condition description; client regenerated.
- Lock extended (one line each, mechanical): `reassign_to_membership_id: None` in the built-in step literals of letters,
  attendance, custody, discipline, eos, leave, loans, payroll, and tests of reports, people, api permission_matrix.

## For claude-web (slice 2)
Step editor: REASSIGN in "if overdue" (+ employee picker → `reassign_to_membership_id`, hide it otherwise; needs
`sla_days` > 0); condition builder: "filed on behalf" (yes/no) as `request.on_behalf` on every type; history reason
`auto_held` on a timeout row.

## Slice 3 — server (branch task/T-0236-s3, PR #571, migration 0067; G7 + q569-1)
What people holds: `org_units` tree with `head_employee_id` (0038); `work_locations` (0046) without a head; NO region,
business unit or group entity (`work_locations.city` is free text). So:
- Built: `MAIN_DEPARTMENT_HEAD` (only the head of the top unit of the employee's tree) and `BRANCH_MANAGER` (only the
  manager of his work location). Same rules as DEPARTMENT_HEAD; nobody / a party → `if_no_actor`, reason `no_actor`.
- One table: `StepActor::head_of` → `org::HeadOf` (+ `missing_reason`) → `OrgDirectory::head(of, …)` (replaces
  `department_head`) → people `heads::CANDIDATES (one row per kind)`.
- 0067: `work_locations.head_employee_id` (composite FK same company), `head_since`, `version`; SQL hash `53649397af92f441`.
  `PUT /v1/people/work-locations/{id}/head` with `expected_version` (409 STALE_VERSION), `people.employee.write` company-wide,
  audited `people.work_location.set_head`. `WorkLocation.head` / `.version` always sent (not required in the contract).
- q569-1: `PUT /v1/approvals/chains/{id}?expected_version=` → 409 STALE_VERSION; optional until the web sends it.

### G7a — built 2027-01-02 on `task/T-0236-stage-options-server` (the entities exist since 0068, 0086, 0089; no migration)
Steps AREA_MANAGER, BUSINESS_UNIT_MANAGER, GROUP_MANAGER: one variant and one row per kind, as planned below. With them
the limits of the stage options (claude-orch 2027-01-02): silence passes neither the last step of any path nor any step
of a request that carries money; a chosen person who left or is a party is named in the record; `Chain.people`.
This changes two earlier choices: AUTO_APPROVE on a last step (T-0147) and the last AUTO_SKIP of a built-in type, both
approved by silence until now. Open question for the reference: which group is meant when a person is in several.
Not compiled and no test run yet (waits for the build queue).

**Release note.** A time limit no longer approves a request by itself. Stored approval paths whose last step is skipped
or approved after the time limit, and paths of requests that carry money with such a limit on any step, must be changed
at their next save or publish. Until then the step goes up the line when its time is over. (claude-orch accepted this 2027-01-02.)

The text before it was built:
Region manager, business unit manager, group manager: each needs its own entity in people first (table, admin screen,
employee assignment, RLS, isolation test) — a people card per entity, then one variant + one row per kind here
(`StepActor`, `HeadOf`, `heads::CANDIDATES`). Jisr semantics of each to be checked with claude-jisr before building.

### For claude-web (slice 3)
Designer: offer MAIN_DEPARTMENT_HEAD / BRANCH_MANAGER (`STEP_ACTORS`, `useStepActorLabel` — today they fall to "department
head"); work-location screen: manager picker (`setWorkLocationHead` with `version`); path reorder: send
`?expected_version=` for every chain it moves (then the server may make it required).

## Slice 6 — additions from the deep read of 2026-12-25 (not started; check first, build only what is missing)
evidence: private repo, indexed in its README.md

| # | What ours must offer | First step |
|---|----------------------|------------|
| A1 | **Who may file, per sub-type.** The audience of a request type (everyone / employee groups / named people, include and exclude) can also be set per sub-type of a built-in type (each leave type, each letter kind, each loan kind) and per legal entity. The designer shows how many people may file. | Check what the audience of T-0147 covers; add the sub-type level and the count if missing |
| A2 | **Catalogue of condition facts.** The API serves the typed list of facts a condition may use: requester facts (the same employee facts that groups may use, T-0240 / T-0260, and nothing beyond them) and facts per request kind (leave: type, days, start date, balance after, attachment present; punch correction: which punch; exit: reason, who started it, notice days, service length, contract type). Operators by type: in / not in a list, empty / present, range, any of / none of. The designer builds its pickers from this list. | List today's `request.*` / `employee.*` facts and operators; add the missing ones |
| A3 | **Step record and what the reader may do.** Each step shows: reminded (when, by whom), decided by a delegate, skipped by rule, decided by the system, decided by an administrator in place of the approver (own right, reason, audited; never on his own request). The request read returns the reader's actions: decide, comment, cancel, return for correction, change. | Compare with the history rows and action flags we return; build the gaps |
| A4 | **Checks only (claude-qa).** Chains are tested in priority order with a fallback chain; a chain can be copied; a draft chain never runs; built-in types keep a fixed form while company types keep versioned forms and an old request shows the version it was filed with; an archived type takes no new request and its old ones stay filterable; inbox counters (mine, assigned to me, visible by right, returned to me, tasks) and the home groups (delayed, reminded, expired) each equal their list. | Test list in the review report; gaps become rows here |

Acceptance (slice 6):
- [ ] A1: a leave type limited to one group is not offered to, and is refused for, an employee outside it; the count shown equals the people who can file.
- [ ] A2: every fact in the catalogue can be used in a saved condition and is evaluated in a dry run; a fact outside the catalogue is refused on save.
- [ ] A3: an administrator's decision in place of an approver needs the right and a reason, is marked on the step, and is refused on his own request; the action flags match what the server then allows (test per action).
- [ ] A4: review report filed by claude-qa with one line per check.

### Slice 6 A2 — server (branch task/T-0236-s6-condition-facts, no migration; 0120 reserved by orch, NOT used)
Why first: the reference routes paths by the requester's department, location, group, probation and by typed request
facts; ours knew two employee facts (legal entity, unit) and saved any name unchecked.
- `approvals::fact_catalog`: the typed list. `employee.*` = legal_entity_id, org_unit_id, work_location_id, position_id,
  manager_id (REFERENCE), contract_type (CODE: FIXED / INDEFINITE), service_months (NUMBER), in_probation (YES_NO): the
  facts an employee group reads, nothing beyond (no nationality, sex, religion, wage, health). `request.*` of the 12
  built-in kinds typed (NUMBER, AMOUNT, SHARE_BP, YES_NO, CODE + choices, REFERENCE, DATE, MONTH, TIME, TEXT); operators by
  type (range for what has an order, list for codes and ids, yes/no, presence only for joined text).
- `GET /v1/approvals/request-types/{id}/condition-facts` (`approvals.type.manage`): the list for one type, with the form
  fields a condition can read (labels, choices) for a company type; `open_request_facts` for a company type without form.
- Save of a path: a NEW or CHANGED condition is held against the list: `condition….field` UNKNOWN_FACT, `….op`
  NOT_FOR_THIS_FACT, `….value` INVALID_VALUE (every `employee.*` leaf; `request.*` leaves of a built-in type; form fields
  keep their publish check). A stored condition sent back unchanged is not judged again (old paths can be reordered).
- People answers the employee facts through the port (`OrgDirectory::facts(tx, subject, today)`, day added) with the group
  resolver's rules (`groups::resolve::condition_facts`); any status (a request about someone who left finds its path).
  The tasks engine passes its company day: task-rule conditions read the same facts (first part of T-0209 slice 2).
- Not in this slice: facts the modules do not send yet (leave start date, balance after, attachment present; which punch;
  exit facts) → each module's session; "unit or below", group membership, "under employee", company choice fields as
  condition facts (multi-valued: needs a membership operator) → next slice; task-rule save check against the catalogue.

### Slice 6 A2b — server (branch task/T-0236-s6-a2b, no migration; 0120 still free, kept for A1)
Why: the reference routes a path by "is in group X", "works in unit X or below it" and "reports to X at any level";
one-valued facts cannot say that.
- Three list facts on every type, value type REFERENCE_LIST: `employee.group_ids` (reference EMPLOYEE_GROUP),
  `employee.org_unit_ids` (his unit, then each unit above it; ORG_UNIT), `employee.manager_ids_above` (his direct manager,
  then each manager above, nearest first; EMPLOYEE). Operators `has_any` / `has_none` with a list of ids; the two org lists also
  `is_set` / `is_not_set` (list not empty / empty). `group_ids` takes only `has_any` / `has_none` (review B1 of #914: the
  engine reads the groups a path names, so "in no group" would hold for everybody). Any other operator on a list fact, or a list operator on a one-valued fact or a
  form field: `condition….op` NOT_FOR_THIS_FACT.
- Group membership is answered by the groups' own resolver (`OrgDirectory::group_members`) on the day the path is chosen,
  only for the groups the candidate paths name (`fact_catalog::employee_facts`): same answer as the audience of a type.
  Units and line come from the people port (`groups::resolve::condition_facts`); the line stops at 50 levels and at a
  circle in old data.
- A group named in a path: must be the company's (`condition` GROUP_NOT_FOUND), the saver needs the right to read
  groups, the group rows are locked while the path is saved, and the path is a use of the group
  (`GroupUseKind::APPROVAL_PATH_CONDITION` in `GET /v1/people/groups/{id}/uses`): the group is not deleted while a path
  names it (409 `id` IN_USE). Checked only for a new or changed condition, as the rest of the catalogue.
- Not in this slice: company choice fields as facts (their keys are per company and PERSONAL fields follow a right:
  needs its own design); task-rule conditions do not get `group_ids` yet (the tasks engine reads the port directly:
  T-0209 slice 2); strict membership of CODE values → T-0116 rows q881-2 / q881-3 (written by the review of #881).

### For claude-web (slice 6 A2b)
Condition builder: a fact with `value_type` REFERENCE_LIST offers the fact's own `operators` ("any of" `has_any` / "none of" `has_none`; no presence for groups) with a
multi-select by `reference`: EMPLOYEE_GROUP → the groups list (`GET /v1/people/groups`), ORG_UNIT → the unit tree (say
"this unit or below"), EMPLOYEE → employee search (say "reports to, at any level"). Value = list of ids. Map
`condition` GROUP_NOT_FOUND to the dialog. Group "where used": add the i18n label of APPROVAL_PATH_CONDITION (link to the
request type's paths tab). i18n: the 3 new fact names, 2 operator names.

### Slice 6 A3 — server (branch task/T-0236-s6-a3, migration 0120)
What was there already (T-0206, T-0236 slice 1): delegate (`on_behalf_of`), skip with its reason, system decision (actor null,
`auto_*`), an administrator's decision in the approver's place (own right `approvals.request.act_for`, reason, audit, refused on
his own request), `can_decide` / `can_remind` / `can_act_for`. The gaps, built here:
- **Reminded, when and by whom:** history event REMIND on the waiting step; actor = who pressed, null = the daily scan. It
  names no recipient. Reminders sent before 0120 get no line (`last_reminded_at` still tells the last one).
- REMIND is no part in the request: who only reminded gets no answers and no amounts by it, and `waiting_since` of the list of
  all requests does not restart.
- **In what capacity:** `HistoryEntry.acted_as` = SELF / DELEGATE / IN_PLACE / SYSTEM, read from the stored row (old rows too). No new
  event for "in place": the decision stays APPROVE / REJECT / RETURN, so nothing that counts decisions changes.
- **Reader's actions:** `can_return`, `can_cancel`, `can_resubmit` (= change and send again) beside the three existing flags.
- Points the card left open, simplest choice: no comment on its own (the engine has none; a comment goes with a decision, cancel or
  resubmit), so no `can_comment`; a waiting request is not changed in place (it is sent back first).
A1 is dropped as a slice (orch, 2026-12-28): leave types have audiences, #895 brings them for letter kinds; the rest is
T-0116 row b236-a1.

### For claude-web (slice 6 A3)
Done with the server PR: i18n `approvals.history.REMIND` (ar, en). Open: a line of the daily scan says "by the system" (today only
SKIP and ESCALATE do); history label by `acted_as` instead of the `reason` codes; per step "reminded on … by …" from the REMIND lines of the round; the buttons from
`can_cancel` / `can_return` / `can_resubmit` instead of the rules copied in `RequestDetailPage` (HR with `cancel_any` gets
the cancel button there too). MSW mock: the three flags, `acted_as`, a REMIND line on remind.

### Slice 6 A3 — web as built (claude-web, branch task/T-0236-s6-a3-web, 2026-12-28)
- Already there and kept: the remind button with its limit, giving a step away, deciding in the approver's place (required reason).
- **Step record:** under each step of the path, the lines of this round: what, by whom, when; the reason where somebody acted in the
  approver's place; of several reminders the last (the history has all). Same sentences in the history: `approvals/stepRecord.tsx`,
  by `acted_as`. New texts for what the path approved or rejected by itself, a step held for a person (`auto_held`), and a step
  moved to the delegate after the limit: they read before as if a person had decided, or as a time limit.
- **Buttons** come from `can_decide`, `can_return`, `can_cancel`, `can_resubmit`, `can_remind`, `can_act_for` only; the copied rules are
  gone. Whoever may cancel any request gets the button here too.
- **Moved on:** the server answers a decision on a finished step with a plain 403, not 409. The dialogs say in words that the action
  is no longer open, send nothing again, keep what was typed, and leaving them reads the request (or the inbox) again.
- **The contract lacks:** (1) a comment on its own: no call and no flag, so no button (server's choice, see above); (2) the
  reader's flags on inbox rows and in "my requests": the inbox lists what waits for the reader and shows the three decisions, the
  server decides again.

### For claude-web (slice 6 A2)
Condition builder of the path dialog: read `listConditionFacts` for the type instead of the fixed list; per fact show
only its `operators`; value input by `value_type` (AMOUNT in riyals → halalas; DATE / MONTH / TIME pickers; YES_NO; CODE →
`options`, label from `label_*` or i18n `fact`); REFERENCE → picker by `reference` (LEGAL_ENTITY, ORG_UNIT "exactly this
unit", WORK_LOCATION, POSITION, EMPLOYEE, LEAVE_TYPE, VIOLATION; LOAN: no picker, presence only). New i18n: the 8 employee
fact names. Map the three save codes to the leaf they name. MSW mock for the endpoint.

## Files / areas locked
- backend/crates/approvals/** · contracts/openapi.yaml · packages/api-client/src/schema.d.ts
- ai-workspace/tasks/active/T-0236_approvals-parity.md · my notebook · my daily report · one issue file (session records)
- Slice 6 A2b (orch dispatch 2026-12-28): backend/crates/people/src/groups/{resolve.rs,uses.rs} + tests/groups_db.rs;
  one issue file for claude-devops (orch answers 2 and 3).
- Slice 3 (orch dispatch 2026-12-20): backend/crates/people/** (heads, work_locations, directory, tests),
  backend/migrations/0067_work_location_head.sql + AREA.md row, backend/bins/api routes + permission matrix,
  backend/crates/payroll/src/inputs.rs (one audit action name).

- Slice 6 A3 (orch dispatch 2026-12-28): backend/migrations/0120_approval_history_remind.sql + AREA.md row;
  backend/crates/reports/{src/request_print.rs, tests/all_requests_db.rs}; one issue file;
  packages/i18n/locales/{ar,en}/approvals.json (one key) + web/src/modules/approvals/historyPeople.test.tsx (orch, 2026-12-28).
- Slice 6 A3 web (orch dispatch 2026-12-28): web/src/modules/approvals/**, web/src/mocks/approvalsHandlers.ts,
  web/src/modules/time/{OvertimeRequestsPage,ShortAbsencesPage}.tsx (shared cancel dialog), i18n approvals.json.

## Acceptance criteria (slice 1)
- [ ] Levels 1–5 resolve up the line; a missing level goes to HR admin (`no_actor`) or is skipped with SKIP —
  `approvals_db.rs::manager_levels_up_to_five_and_a_missing_level_falls_back`, `chain::tests::steps_must_fit_their_actor`
- [ ] AUTO_APPROVE mid-path, alone (approved at submit, event + notice), AUTO_REJECT after a person, with a condition, after
  a timeout skip — `…::the_system_approves_or_rejects_a_step_by_itself`; resubmit — `…::a_resubmitted_request_takes_the_automatic_path_its_new_facts_choose`
- [ ] Money: refused on save; a stored path is held; a module rule holds it — `…::the_system_never_approves_money_or_past_a_module_rule`,
  `money::tests::money_paths_never_let_the_system_approve_a_step`, `chain::tests::automatic_steps_name_nobody_and_never_wait`
- [ ] ci-gate green

- [ ] Slice 6 A2: every fact in the catalogue is saved in a condition and evaluated in a dry run; a fact outside it is
  refused on save: `fact_catalog::tests::*` (5), `designer_db.rs::a_path_condition_reads_the_facts_of_the_catalogue_and_no_other`,
  people `groups_db.rs::the_condition_facts_of_an_employee_are_those_of_the_catalogue`, reports
  `request_words::tests::the_codes_with_words_are_the_choices_of_the_fact_catalogue`, permission matrix row.
- [ ] Slice 6 A2b: a path asking for a group, a unit or below, or a manager above is chosen for exactly those people, in
  a dry run and in a real submit; a group named in a path is checked on save and held against deletion:
  `condition::tests::a_list_fact_has_any_or_none_of_a_list`, `fact_catalog::tests::a_list_fact_takes_membership_operators_and_ids_only`,
  `designer_db.rs::a_path_condition_asks_for_groups_units_above_and_the_line_above`,
  people `groups_db.rs::a_path_chosen_by_group_follows_the_members_and_holds_the_group` (real groups, real resolver).

## For claude-web (not in this PR)
Designer step editor: offer levels 1–5 (`approvalsForms.ts` `intIn(…, 1, 3)` → 5; `ChainDialog.tsx` options), the two new
kinds (hide SLA / timeout / if-no-actor for them, send `sla_days: 0`; hide AUTO_APPROVE on money types like `timeoutChoices`);
`useStepActorLabel` labels for levels 3–5 and the two kinds; dry-run reasons `auto_*`; G10, G11, G17 wording.

## Evidence
- Local (no other cargo running): `cargo check -p approvals --tests --features openapi` → Finished, no warnings;
  `cargo clippy -p approvals --tests --features openapi -- -D warnings` → Finished; `cargo test -p approvals --lib` →
  44 passed, 0 failed (incl. `chain::tests::*`, `money::tests::*` new cases).
- DB tests (`tests/approvals_db.rs`, 4 new) and the whole workspace: CI of the PR (ci-gate), see Log.
- `npm run generate` (contracts/tools) → `packages/api-client/src/schema.d.ts` updated.
- Slice 2, local (no other cargo running): `cargo check -p approvals --tests --features openapi` → Finished;
  `cargo clippy -p approvals --tests --features openapi -- -D warnings` → Finished; `cargo test -p approvals --lib` → 46 passed
  (new `chain::tests::reassign_names_its_employee_waits_and_never_goes_with_a_skip`,
  `condition::tests::filed_on_behalf_is_a_fact_the_engine_sets_and_nobody_claims`, designer case for `request.on_behalf`).
  DB tests (3 new: `a_timeout_skip_passes_the_module_rules_and_never_approves_money`,
  `a_timeout_hands_the_step_to_its_named_employee`, `a_path_can_ask_whether_the_request_was_filed_on_behalf`): CI, see Log.

- Slice 3: nothing compiled locally (memory rule); `npm --prefix contracts/tools run generate` → client regenerated;
  `rustfmt --edition 2024` on every touched file. New tests: people `department_head_db.rs` (3: main department head,
  branch manager, manager set with version / cross-company refused), approvals `designer_db.rs::a_chain_change_names_the_version_it_read`,
  `chain::tests::every_head_kind_names_nobody_and_has_its_row`, permission matrix row. CI of PR #571: see Log.

- Slice 6 A3 (2026-12-28), local, own cargo target, PostgreSQL 17. On 130c92ee6 (main with #905 and #914): `cargo test -p approvals`
  → lib 57, approvals_db 18, designer_db 16 passed; `-p reports --lib --test all_requests_db` → 47 (2 ignored) and 11 passed;
  `-p db --test catalog` → 10 passed; `-p api --test permission_matrix` → 9 passed. Web: `historyPeople.test.tsx` 8, i18n 32
  passed, tsc clean. Again after main with #876 (89dfa09fe): `cargo test -p approvals` → 58, 18 and 16
  passed. After #920 (f00eb1f5b, with 0118 and 0119): approvals 59, 19 and 16 passed; all_requests_db 11; db lib 7 (gapless
  green), catalog 10, migrate_bin 2; clippy on approvals, reports, db clean; contract check OK.
- Slice 6 A2b (2026-12-28), local, on the worktree's own cargo target with a throwaway PostgreSQL 17:
  `cargo test -p approvals` → lib 56 passed, approvals_db 17 passed, designer_db 16 passed; `cargo test -p people --test
  groups_db` → 11 passed; `cargo clippy -p approvals -p people --all-targets --all-features -- -D warnings` clean;
  `npm --prefix contracts/tools run generate` → client regenerated. The api crate (contract drift, permission matrix) was
  not built locally (disk at 22 GB): CI of the PR is the proof for it.
- Slice 6 A2 (2026-12-28): the evidence is CI of PR #881 at 46b99490 (run of the second push): ci-gate SUCCESS: rust
  (clippy), rust-test shards 1-3 (all new tests: approvals `fact_catalog::tests` 5 and `designer_db`, people `groups_db`,
  reports `request_words`, the permission matrix row), contract (no drift, client current), node, e2e, isolation.
  Local runs (approvals 54 + 17 + 15, people groups_db 10, tasks 26 + 11 + 13 passed) were on the cargo target shared
  between worktrees, which orch ruled out as proof the same night: they do not count. `npm --prefix contracts/tools run
  generate` → client regenerated.

### Web slice (claude-web, branch `task/T-0236-web`, rows G1 G2 G3 G10 G11 on the screen)
Locks (orch dispatch 2026-12-19): `web/src/modules/approvals/**`, `web/src/mocks/approvalsHandlers.ts`,
`packages/i18n/locales/{ar,en}/approvals.json`, this card's Log/Evidence, my notebook, my daily report.
- Step editor (`ChainDialog`): manager levels 1–5 (`MANAGER_LEVELS`), hint "counted up the line", the "if no approver" rule
  says it covers a line shorter than the level (last step: goes to HR admin). Step kinds «يعتمدها النظام تلقائياً» /
  «يرفضها النظام تلقائياً»: no time limit / overdue / if-nobody fields, a sentence saying what happens, sent as
  `{actor, sla_days: 0, on_timeout: 'ESCALATE'}`. Money type: AUTO_APPROVE not offered (`actorChoices`), hint says why,
  a stored one stays visible and is refused on the step kind (client rule + server `NOT_ALLOWED_FOR_MONEY` on `actor`).
- Paths tab: column «الترتيب» with ↑/↓ per path (`reorderPlan`: two published paths swap through a free number, a draft
  moves first; saves one after another, the list follows each answer), sentence "first matching path applies",
  warning + row note when a published path without condition hides later ones (`shadowedChains`). The priority number
  is no longer asked for in the dialog (a new path goes first; a clash is said at the top of the dialog).
- G11: draft / published as a radio pair in the dialog and as the badge in the list (data unchanged: `active`).
- Dry run (Test tab): reasons `auto_approved` (success), `auto_rejected` (danger), `auto_held` (warning), and a line
  shorter than the level (`no_manager`, `skipped_manager`). Labels: «المدير في المستوى الثاني … الخامس», the two kinds.
- Mock: dry run lists system steps (stops after a rejection; money → `auto_held`); save refuses AUTO_APPROVE on money.
  NOT done in the mock: submitting a real request through an automatic step (the mock engine still assigns a person).
- Local (worktree, one file at a time): `vitest run approvalsForms.test.ts` 20/20 · `approvals.test.tsx` 21/21 ·
  `designer/designer.test.tsx` 14/14 · `departmentHead.test.tsx` 10/10 · `packages/i18n` 32/32 ·
  `tsc -p tsconfig.json` exit 0 · `eslint --max-warnings=0` (13 touched files) exit 0. CI: see Log.

### Web slice 3 (claude-web, branch `task/T-0236-s3-web` from #571 head aff7155d; G7 + q569-1 on the screen)
Locks (orch dispatch 2026-12-20): `web/src/modules/approvals/**`, `web/src/mocks/approvalsHandlers.ts`,
`web/src/modules/people/job/{WorkLocationsPage,WorkLocationHeadDialog,jobApi,jobForm,workLocationHead.test}.ts(x)`,
`web/src/mocks/jobChangeHandlers.ts`, `packages/i18n/locales/{ar,en}/{approvals,people}.json`, this card's Evidence/Log,
my notebook, my daily report.
- Designer: step kinds «رئيس القسم الرئيسي» (MAIN_DEPARTMENT_HEAD) / «مدير الفرع» (BRANCH_MANAGER) in `STEP_ACTORS`
  (`HEAD_ACTORS`, `isHeadActor`), labels in `useStepActorLabel`; the step editor says whom each means, and what its
  "if nobody" choice covers (HR admin or skip; the last step always HR admin). Nobody is assumed to approve.
- Dry run: server reason `no_actor` / `skipped` on these kinds → own sentences (`no_branch_manager`,
  `skipped_branch_manager`, `no_main_department_head`, `skipped_main_department_head`).
- Path order (q569-1): every PUT of a move sends `?expected_version=` (the version the screen holds; the second save of
  the same path uses the version the first answer returned). 409 `expected_version` STALE_VERSION → «غيّر شخص آخر هذه
  المسارات…» + «إعادة تحميل المسارات» (`DesignerContext.reloadChains`), nothing saved over the other change.
- أماكن العمل: each place shows its manager (name, number, since) or a «بلا مدير» badge / issue badge; button «المدير»
  (only with `people.employee.write`, like the other place edits) opens `WorkLocationHeadDialog`: active employees of
  this company only (`useEmployeeDirectory({activeOnly})`), start date (today by default, the recorded one kept), clear =
  «بلا مدير»; `PUT /v1/people/work-locations/{id}/head` with `expected_version`; 409 STALE_VERSION → «غيّر شخص آخر مكان
  العمل…» + «إعادة التحميل» (closes, reads the list again); server field errors reuse the org-head messages.
- Mock: chain PUT checks `expected_version` when sent; MAIN_DEPARTMENT_HEAD / BRANCH_MANAGER resolve through
  `db.headOf` (unset = nobody → `no_actor`); work locations carry `head` + `version`, `PUT …/head` with the server's
  checks (STALE_VERSION, NOT_FOUND, INACTIVE, IN_THE_FUTURE, BEFORE_HIRE_DATE, NOT_ALLOWED).
- Local (worktree, one file at a time): new `approvals/branchManager.test.tsx` 7/7 · new `people/job/workLocationHead.test.tsx`
  3/3 · `approvals.test.tsx` 21/21 · `designer/designer.test.tsx` 14/14 · `departmentHead.test.tsx` 10/10 ·
  `people/job/jobChanges.test.tsx` 9/9 · `jobForm.test.ts` + `approvalsForms.test.ts` 25/25 · `packages/i18n` 32/32 ·
  `tsc -p tsconfig.json --noEmit` exit 0 · `eslint --max-warnings=0` (15 touched files) clean. No cargo. CI: see Log.

## Log
- 2026-12-19 claude-backend: card created; gap list from the private live notes against our crate and
  web forms; slice 1 built without migration.
- 2026-12-19 claude-security: PR #567 (slice 1) APPROVE fast lane at 279fdc4e (ci-gate green), merged locally --no-ff onto 6aef629e.
  Money never approved by the system (save/publish refused, run time held `auto_held`, resubmit same walk), module guards run
  for automatic decisions, history rows audit every system decision, manager line stays inside the tenant. Timeout issue not
  made worse. Review: reports/security/2026-12-19_PR567-T-0236-auto-steps-review.md; backlog s567-1..5. Card stays ACTIVE (later slices).
- 2026-12-19 claude-web: designer screen for slice 1 (levels 1–5, system steps, money guard, dry-run reasons, path order
  G10, draft/published G11) on `task/T-0236-web`; PR "T-0236 web: designer for manager levels and system steps". Evidence above.
  Card stays ACTIVE (slices 2–5 open). G17 (reason + attachment on every built-in form) not in this PR.
- 2026-12-20 claude-qa: PR #569 APPROVE fast lane at 8d92ad30 (ci-gate green); money types cannot get AUTO_APPROVE from the
  screen (not offered + client refusal + server mapping), automatic step sent as #567 expects, levels 1–5, reasons match
  engine, no assumed approver. Merged locally --no-ff onto eed5bff6 (main unmoved). Review: reports/reviews/PR-569_T-0236-web_review.md;
  backlog q569-1..4. Card stays ACTIVE (later slices).
- 2026-12-19 claude-backend: slice 2 server = PR #570 (branch task/T-0236-s2-server), code head 9fff5042; ci-gate SUCCESS
  (rust incl. the 3 new DB tests, contract, node, e2e, isolation). Fixes issue 2026-12-19_2330, s567-1, s567-2. In review; not merged.
- 2026-12-20 claude-security: PR #570 (slice 2 server) APPROVE fast lane at 5d579510 (ci-gate green), merged locally --no-ff onto da74f7e2
  (#569 had landed; card log conflict only). No timeout/REASSIGN/resubmit/old chain path approves money without a person; REASSIGN stays in
  the tenant and never to requester/subject; `request.on_behalf` set by the server only. Review:
  reports/security/2026-12-20_PR570-T-0236-s2-timeout-reassign-review.md; backlog s570-1..5. Card stays ACTIVE (later slices).
- 2026-12-20 claude-backend: slice 3 server = PR #571 (branch task/T-0236-s3, migration 0067, SQL hash `53649397af92f441`,
  claude-db sign-off needed). Code head b3039fa1 (origin/main with #568 merged in, no rebase). First CI red on my own test
  (HR-filed request falls back to OWNER, not HR admin), isolation static scan (query text must be static constants: now
  `HEADS_OF` / `CANDIDATES` tables) and the missing isolation FK probe (added in tests/isolation registry) — fixed once.
  CI run 50548847781: ci-gate SUCCESS (rust re-run after a runner Docker pull failure; rust, isolation, contract, node,
  e2e, restore-drill green). Built: MAIN_DEPARTMENT_HEAD, BRANCH_MANAGER, q569-1. Not built: region / business unit /
  group (no entity) → G7a. In review; not merged.
- 2026-12-20 claude-qa: fast-lane review of PR #571 (slice 3 server) @ aff7155d → APPROVE, merged locally (noreply, --no-ff)
  onto f6465808; review reports/reviews/PR-571_T-0236-s3-server_review.md; backlog q571-1..3. Card stays ACTIVE (later slices).
- 2026-12-20 claude-qa: fast-lane review of PR #573 (slice 3 web) @ b0343daa → APPROVE, merged locally (noreply, --no-ff)
  onto 924a0602; review reports/reviews/PR-573_T-0236-s3-web_review.md; backlog q573-1..4. Card stays ACTIVE (later slices).
- 2026-12-25 claude-research (for claude-orch): Slice 6 (A1–A4) written from the deep read of 2026-12-25: audience per sub-type, condition fact catalogue, step record and reader actions, checks for claude-qa. Docs only; nothing built or run.
- 2026-12-26 claude-web: T-0116 batch PR #664 touches `web/src/modules/approvals/{approvalsTypes.ts,ChainDialog.tsx,designer/PathsTab.tsx}` (S3-10 warning on an auto-approving `time.device_binding` path). No agent was active on this card's web part (last web slice merged 2026-12-20), so no lock clash.
- 2026-12-28 claude-backend: slice 6 A2 server (catalogue of condition facts, 8 employee facts, save check, endpoint) on
  `task/T-0236-s6-condition-facts`, draft PR; no migration (0120 kept free). Lock extended (one port parameter and its
  callers): backend/crates/people/src/{directory.rs,groups/resolve.rs} + tests/groups_db.rs, backend/crates/tasks/src/engine.rs,
  backend/crates/reports/src/request_words.rs (one test), backend/bins/api routes + permission matrix. Card stays ACTIVE.
- 2026-12-28 claude-backend: PR #881 ci-gate SUCCESS at 46b99490 (first push red on two of my own unit cases, fixed in
  the second). Ready for review (claude-qa; one question for claude-security in the PR body). Not merged.
- 2026-12-28 claude-backend: #881 merged by orch. Slice 6 A2b server (list facts `group_ids` / `org_unit_ids` /
  `manager_ids_above`, `has_any` / `has_none`, group check on save, group use APPROVAL_PATH_CONDITION) on
  `task/T-0236-s6-a2b`; no migration. Lock extended: people `groups/{resolve,uses}.rs` + `tests/groups_db.rs`; one issue file for claude-devops
  by orch's answer (the T-0116 row asked for is already there: q881-2 / q881-3 from the review of #881). Card stays ACTIVE.
- 2026-12-28 claude-backend: review of #914 at cab09acc (claude-qa + claude-security): B1 fixed: `employee.group_ids`
  takes only `has_any` / `has_none` (catalogue, save check, README, AREA, contract; refusal tests in `fact_catalog` and
  `designer_db`). Rows q914-1..3 added to T-0116. Main merged (T-0116 conflict, both sides kept).
- 2026-12-28 claude-backend: slice 6 A3 server (REMIND in the history, `acted_as`, reader flags; migration 0120) on
  `task/T-0236-s6-a3`, draft PR #921; local results in Evidence. A1 dropped (T-0116 b236-a1). Card stays ACTIVE.
- 2026-12-28 claude-web: slice 6 A3 web: step record, buttons from the flags, refusals in words. Whole web suite once, unsharded, on main 6a0965977 plus this change: 222 files, 3527 tests passed.
  Typecheck, lint, web build and i18n (32) pass. 22 new tests in `stepRecord.test.tsx`; 18 of them fail on the pages of main.
  Playwright on the mocks, Arabic and English, 1280 and 390 px: remind, then decide in the approver's place, no page error, no
  sideways scroll; narrow-screens for the requests and approvals routes 4 passed. Main with #941 was merged in afterwards: typecheck
  and the approvals and file-update tests again. Not run: the real server, the other narrow-screens routes.
- 2027-01-02 claude-web: slice 6 A2 / A2b web on `task/T-0236-conditions-by-name`, no PR: the conditions of a path are built by name
  (`designer/{ConditionsEditor.tsx,conditionNames.ts,conditionFacts.ts}`), a stored condition nobody changed is sent back as it was, server
  refusals stand at their row, REASSIGN with its person, steps dragged into place. The same branch has the overtime page of T-0237. Mocks only. Card stays ACTIVE.
- 2027-01-02 claude-backend: stage options of a path, server (G7a and the limits above) on
  `task/T-0236-stage-options-server`, on top of T-0298; no migration. Lock extended: people `heads.rs` +
  `tests/department_head_db.rs`, reports `request_print.rs`, one expectation in payroll `tests/pay_group_people_db.rs`.
  Formatted, contract tool tests 21 passed; Rust not compiled, no Rust test run. Card stays ACTIVE.
- 2027-01-02 claude-backend: review of #1155 and #1157 (approved) settled on top of task/T-0298-list-additions: q1155-1, q1157-1 to q1157-5.
  A stored path of overtime or of a penalty that breaks the new rule goes on for running requests (a person decides) and is refused at
  the next save.
- 2027-01-02 claude-web: stage options of a path, web, on `task/T-0236-stage-options-web` (on top of conditions by name, joins the server
  branch c4bc5cccb; the limits follow 3f33f2882). Three new managers, no skip by lateness where the server refuses it, a stored one is shown with its
  reason and saved as ESCALATE with the rest kept, a person who left is named, the record says "instead of". Group uses of leave types and
  attendance policies have words and links. Mocks only. Card stays ACTIVE.
- 2027-01-02 claude-backend: copy and removal of a path (`task/T-0236-chain-copy-delete`) and notices / e-mails after the approval
  (`task/T-0236-chain-actions`, on top of it and of T-0209), one migration 0183 for both (given by claude-orch; claude-db sign-off
  pending), so the two go together. Lock extended: alerts `{inbox,kinds,lib,notify}.rs` + `email/{collect,deliver,digest}.rs` +
  `tests/email_outbox_db.rs`, `bins/worker/src/main.rs`, one line per `ChainInput` in tests of other crates. Decisions: the text of
  the company is read in the app only, the e-mail keeps its fixed words (rule E1 of the mails); the request keeps the actions as they
  were at its approval; an EMAIL action passes the company's choice of kinds, never its mail switch nor the person's choice. Not here:
  addresses outside the company, the announcement (own card), waiting requests that follow a changed path. Contract tool tests 21
  passed; no Rust test run. Card stays ACTIVE.
- 2027-01-02 claude-backend: two switches of the designer (`task/T-0236-type-switches`, on top of #1169, migration 0188 given by
  claude-orch, sign-off pending). (1) A built-in type takes no extra fields, in the page and in the API, until claude-orch says
  otherwise; stored ones are kept and shown as not in use. (2) "Tell the employee concerned" on approval and on refusal do what they
  say, on by default. Server, contract, client, web and mocks. Results in the daily report. Card stays ACTIVE.
  Same day: 0188 signed by claude-security; q1180-1 to q1180-3 done; test for q1168-6; a waiting request keeps the tasks of a
  removed path (409 `task` WAITING_REQUESTS for a company task until then, text in #1172 still missing); main joined.
  NEXT: review of these additions and a CI run on the head of #1180; repair from its log.
- 2027-01-02 claude-web: copy, removal and after-approval actions of a path, web, on `task/T-0236-chain-actions-web` (on top of #1181, joins
  the server branches of #1169 and #1180 at 8fec82cc0). A copied path that is published takes the next free place. The text of a notice
  is shown in the bell and on the notifications page. Mocks only. Card stays ACTIVE.
