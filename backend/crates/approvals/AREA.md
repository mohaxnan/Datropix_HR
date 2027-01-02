# AREA — backend/crates/approvals (ADR-0014 change map)

Owner: **claude-backend** · second reviewer: **claude-qa** (+ claude-security for RLS / permissions) · bible: spec
`approvals-engine.md` v1.0, `approvals-engine-design-delta.md`, ADR-0010 (outbox, jobs), ADR-0002, module-boundaries.md
(layer 2). migration 0016. Human intro: [README.md](README.md).

## 1. Purpose
Request types, approval chains (priority + safe conditions + ordered steps), decisions, delegations, timeouts and the
append-only approval history; effects leave through the outbox.

## 2. Entry points / public interface
| Item | Where | Notes |
|------|-------|-------|
| `Approvals` (database + `OrgDirectory` + `Clock`), `PERMISSIONS`, event types, `STEP_TIMEOUT` | `src/lib.rs` | every request/delegation service first requires `approvals.type.read` at any scope (module gate) |
| `Condition`, `Facts`, `validate_facts` | `src/condition.rs` | closed enum parsed from JSON; depth ≤ 4, ≤ 50 leaves; missing fact / type mismatch → false |
| `StepSpec`, `StepActor`, `OnTimeout`, `select_chain`, `validate_steps` | `src/chain.rs` | highest-priority active matching chain; no condition = fallback |
| `config::{list_types, create_type, update_type, list_chains, create_chain, update_chain}` | `src/config.rs` | `approvals.type.manage`; audited before/after; chain edit = `version + 1` |
| `config::{bound_chain, save_bound_chain}`, `requests::submit_in_bound` | `src/config.rs`, `src/requests.rs` | T-0250 S3; the chain of ONE record of a module (a pay group): the module names it at the submit; same step checks, right and audit |
| `requests::{submit, decide, cancel, resubmit, get, list_mine, inbox, history_by_actor}` | `src/requests.rs` | row lock per transition; history + audit in the same tx |
| `overview::{list, export_rows, record_export}` | `src/overview.rs` | T-0206; all requests in reach: one condition for rows, total, search and file |
| `bulk::decide` | `src/bulk.rs` | T-0298; several waiting requests, each through `requests::decide_one` in its own tx |
| `requests::{list_mine_of, count_mine}`, `overview::counts` | `src/requests.rs`, `src/overview.rs`, `src/counts.rs` | T-0298; filter, search (`Found`) and counts per state |
| `my_approvals::{list, counts}` | `src/my_approvals.rs` | T-0298; what waits for one approver plus what was decided by him or in his name |
| `stand_in::{hand_over, decide_for}`, `StandInGuard` | `src/stand_in.rs`, `src/lib.rs` | T-0206; the approver is away |
| `remind::{remind, before_limit}` | `src/remind.rs` | T-0206; by a press / daily scan; at most one a day for a request |
| `delegations::{create, list_mine, revoke}` | `src/delegations.rs` | Saudi civil-date window; shares authority; audited |
| `timeout::{StepTimeoutHandler, handle}` | `src/timeout.rs` | registered in `bins/worker` |
| `OrgDirectory`, `MembershipDirectory` | `src/org.rs` | port to the people module (+ `audience_candidates`, T-0147) |
| `designer::{get_form, put_form, discard_draft, preview_audience, publish_check, publish, available, dry_run}` | `src/designer.rs` | T-0147 request designer; form = `src/form.rs`, audience = `src/audience.rs`, templates = `src/templates.rs` |
| `config::{set_audience, set_after_approval, delete_type}` | `src/config.rs` | T-0147; `approvals.type.manage`, audited |
| `kinds::{REQUEST_KINDS, kind, codes, of_module, decision_jobs}` | `src/kinds.rs` | T-0234; one descriptor per built-in request kind, read by `money`, `request_names`, tasks and the worker |

## 3. Invariants
| # | Invariant | Guarded by |
|---|-----------|------------|
| 1 | Chain = highest-priority active chain whose condition matches; no match and no fallback → 422 `NO_MATCHING_CHAIN` | `chain::tests::selection_priority_conditions_inactive_and_fallback`, `tests/approvals_db.rs::chain_selection_by_priority_condition_and_fallback` |
| 2 | Conditions are data, never code; invalid ones are refused on save with a JSON path | `condition::tests::*` |
| 3 | Requester and subject never decide their own request; a missing / self actor goes to HR_ADMIN (else OWNER) with an ESCALATE row | `tests/approvals_db.rs::self_approval_is_impossible_and_a_missing_actor_falls_back_to_hr_admin` |
| 3b | DEPARTMENT_HEAD = the nearest head up the unit tree who can approve and is neither requester nor subject; nobody → the step rule; a step passed over or sent to the fallback always has a history row with the reason (`no_actor` / `no_department_head` / `self_actor`) (T-0171). MAIN_DEPARTMENT_HEAD (head of the top unit only) and BRANCH_MANAGER (manager of the work location only) follow the same rules, reason `no_actor` (T-0236). Head kinds = ONE table: `StepActor::head_of` → `org::HeadOf` (reason) → `OrgDirectory::head` (people `heads::CANDIDATES`) | `backend/crates/people/tests/department_head_db.rs`, `chain::tests::every_head_kind_names_nobody_and_has_its_row` |
| 4 | Running requests use the steps snapshot taken at submit | `approval_requests.steps` (copied in `submit` / `resubmit`) |
| 5 | RETURNED → resubmit starts a new round; history of every round stays | `…::returned_request_resubmits_into_a_new_round_and_keeps_history` |
| 6 | A delegation counts only inside its date window; history records `on_behalf_of` | `…::delegation_honours_its_date_window_and_records_on_behalf_of` |
| 7 | Timeouts act only on the activation they were made for (idempotent) | `…::timeouts_skip_escalate_and_delegate_on_the_fake_clock` |
| 8 | `request.approved` / `.rejected` / `.cancelled` are published in the deciding transaction | `…::approve_through_every_step_emits_request_approved_in_the_outbox` |
| 9 | History is append-only; a terminal status never changes (DB) | `…::history_is_append_only_and_a_terminal_status_never_changes` |
| 10 | Tenant isolation of the 6 tables (+ `approval_form_versions`, T-0147) | `backend/crates/db/tests/isolation.rs`, `tests/isolation` (registry + FK probes) |
| 11 | Role × endpoint matrix | `bins/api/tests/permission_matrix.rs` |
| 12 | A request keeps the form version (fields) and path it was submitted with; published versions are immutable (DB) | `tests/designer_db.rs::expense_template_routes_by_amount_and_old_requests_keep_their_version` |
| 13 | Drafts are never submittable; the audience is enforced on submit, on-behalf submit, picker and dry-run | `…::a_draft_type_is_invisible_and_cannot_be_submitted`, `…::audience_is_enforced_on_submit_on_behalf_and_in_the_picker` |
| 14 | Answers: validated on the server; visible to the requester, the deciders and `approvals.request.read` in reach only; never in audit, outbox, jobs, notifications, history (answers are not in `RequestRow`) | `…::answers_are_validated_shown_only_to_the_right_people_and_never_leak`, `form::tests::*` |
| 15 | Silence never approves a request: a time limit passes neither the last step of any path (`NOT_ON_LAST_STEP`) nor any step of a request that carries money or that a person must approve (`NOT_ALLOWED_FOR_MONEY`; type, amount facts or an AMOUNT field of the form). Refused on save and at publish; a stored path escalates with an audit row (T-0160, T-0236) | `money::tests::silence_never_decides_money_nor_the_last_step`, `…::a_timeout_never_approves_a_custom_request`, `…::silence_decides_no_step_of_a_form_with_an_amount`, `tests/approvals_db.rs::silence_never_passes_the_last_step` |
| 16 | Publish refuses a path that can end with nobody (no fallback), missing condition fields and an empty audience; every designer type gets a fallback chain (HR admin → OWNER) | `…::publish_guards_and_draft_deletion` |
| 17 | Built-in module submits (no answers) behave exactly as before, also after extra fields are published | `…::a_builtin_type_gets_an_extra_field_and_module_submits_are_unchanged` |
| 18 | The list of all requests shows a request exactly when `get` opens it for a reader who is no party; total, search and file tell nothing more; no facts in it | `backend/crates/reports/tests/all_requests_db.rs::a_reader_learns_only_of_requests_he_may_open` |
| 19 | Amounts of payroll, EOS, loans and penalties need the module's right for a reader who is no party | `…::amounts_need_the_right_of_their_module`, `money::tests::pay_facts_are_facts_of_their_type` |
| 20 | One reminder a Saudi day for a request, only to people who may decide now; whoever sent the request needs no right for it (T-0298), for anybody else a request out of reach answers as an unknown one | `…::one_reminder_a_day_goes_to_whoever_may_decide`, `…::the_scan_reminds_before_the_limit_once` |
| 21 | A step taken over: never by a party of the request, never a second step of the round, never by a preparer of the payroll run; both names in the history and the audit log | `backend/crates/reports/tests/all_requests_db.rs::the_step_of_an_absent_approver_is_taken_over`, `…::nobody_decides_two_steps_by_taking_one_over`, `backend/crates/payroll/tests/payroll_db.rs::whoever_prepared_a_run_never_approves_it_in_a_place` |
| 22 | DIRECT_MANAGER levels 1–5 walk up the subject's line; a level the line does not reach follows `if_no_actor` (T-0236) | `chain::tests::steps_must_fit_their_actor`, `tests/approvals_db.rs::manager_levels_up_to_five_and_a_missing_level_falls_back` |
| 23 | AUTO_APPROVE / AUTO_REJECT steps are decided by the system when they become active (history row without actor, reason `auto_approved` / `auto_rejected`), on submit, resubmit and every advance; the system never approves a money type nor past a module's decide guard: the step waits for HR admin (`auto_held`) (T-0236) | `…::the_system_approves_or_rejects_a_step_by_itself`, `…::a_resubmitted_request_takes_the_automatic_path_its_new_facts_choose`, `…::the_system_never_approves_money_or_past_a_module_rule`, `money::tests::money_paths_never_let_the_system_approve_a_step` |
| 24 | A timeout skip asks the module's decide guards like a person's approval: refused → HR admin (`auto_held`, audit `approvals.request.timeout_rule_held`); a guard that fails (server error) returns the error (job retries), also at submit onto an automatic step; money never approves by the clock (T-0236 s2, s567-1) | `…::a_timeout_skip_passes_the_module_rules_and_never_approves_money` |
| 25 | `on_timeout` REASSIGN hands the step to its named active employee (never a party, never the holder again → ESCALATE); refused on save without him, with `sla_days` 0, or named next to another choice (T-0236 G6) | `chain::tests::reassign_names_its_employee_waits_and_never_goes_with_a_skip`, `…::a_timeout_hands_the_step_to_its_named_employee` |
| 26 | `request.on_behalf` is set by the engine when it chooses a path (submit, resubmit, dry-run), never stored, never claimable by a fact; fits every type's conditions (T-0236 G12) | `condition::tests::filed_on_behalf_is_a_fact_the_engine_sets_and_nobody_claims`, `designer::tests::conditions_must_name_existing_condition_fields_and_options`, `…::a_path_can_ask_whether_the_request_was_filed_on_behalf` |
| 27 | A path condition reads only the facts of the catalogue (`fact_catalog`): the employee facts on every type, the module's typed facts on a built-in type; a fact outside it, an operator that does not fit its type and a value of another type are refused on save with the leaf's path; a stored condition sent back unchanged is not judged again. `GET …/condition-facts` lists exactly what a save accepts; the org port answers only the catalogue's employee keys (T-0236 slice 6 A2) | `fact_catalog::tests::*`, `tests/designer_db.rs::a_path_condition_reads_the_facts_of_the_catalogue_and_no_other`, people `groups_db.rs::the_condition_facts_of_an_employee_are_those_of_the_catalogue`, reports `request_words::tests::the_codes_with_words_are_the_choices_of_the_fact_catalogue` |
| 28 | A list fact (`employee.group_ids`, `org_unit_ids`, `manager_ids_above`) is asked only with `has_any` / `has_none` (the two org lists also with `is_set` / `is_not_set`; `group_ids` never, because only the groups a path names are read and "in no group" would hold for everybody), and `has_any` / `has_none` fit no other fact; group membership in a path is the answer of the groups' resolver on the day the path is chosen; a group named in a new or changed condition must be the company's and readable by the saver, and a path that names a group is a use of it: the group is not deleted meanwhile (T-0236 slice 6 A2b) | `condition::tests::a_list_fact_has_any_or_none_of_a_list`, `fact_catalog::tests::a_list_fact_takes_membership_operators_and_ids_only`, `tests/designer_db.rs::a_path_condition_asks_for_groups_units_above_and_the_line_above`, people `groups_db.rs::a_path_chosen_by_group_follows_the_members_and_holds_the_group` |
| 29 | A chain with `bound_to` belongs to one record: never active (DB CHECK), never listed, changed or chosen as a path of its type; a request sent on it keeps its steps like any other (T-0250 S3) | `backend/crates/payroll/tests/pay_group_people_db.rs::each_group_is_approved_by_its_own_people_in_their_order`, `…::a_change_reaches_the_next_sending_and_never_a_run_already_sent` |
| 29 | A reminder is a REMIND line of the history on the waiting step (actor = who pressed, null = the scan); it is no part in the request: it opens no answers and no amounts to its actor (`acted_on`) and does not restart the wait (`overview`, `waiting_since`). `HistoryEntry.acted_as` is read from the row: SELF / DELEGATE / IN_PLACE / SYSTEM (T-0236 slice 6 A3) | `backend/crates/reports/tests/all_requests_db.rs::one_reminder_a_day_goes_to_whoever_may_decide`, `…::whoever_reminds_learns_no_amount_by_it`, `…::the_scan_reminds_before_the_limit_once`, `requests::tests::a_history_row_says_in_what_capacity_it_was_written` |
| 30 | `can_return`, `can_cancel`, `can_resubmit` of the request read ask the questions of `decide`, `cancel`, `resubmit`: what is not offered is refused. A change to one of the three services changes its flag (`may_cancel` and `cancel` share their checks) (T-0236 slice 6 A3) | `tests/approvals_db.rs::the_actions_a_reader_is_offered_are_those_the_server_takes` |
| 31 | One call decides several requests, each for itself: a refusal holds up no other. What carries money (type, amount facts, or an AMOUNT field of its form) or is decided alone (`needs_person`) is refused there, also for REJECT, and the inbox says so (`bulk_refusal`). Unknown, foreign and decided requests have one code, and money is named only to whoever may decide the request (T-0298) | `tests/approvals_db.rs::several_requests_are_decided_each_for_itself_and_money_never`, `tests/designer_db.rs::a_form_with_an_amount_is_not_decided_in_a_list`, `bulk::tests::*` |
| 32 | The counts of a list use the condition of its rows, without the chosen state (T-0298) | `tests/approvals_db.rs::my_requests_are_filtered_and_counted_by_state`, `backend/crates/reports/tests/all_requests_db.rs::a_reader_learns_only_of_requests_he_may_open` |
| 33 | A person the path names for a step (PERSON, REASSIGN) who has left or is a party never gets it, and the system's history row names him in `on_behalf_of` (`chosen_person_left`, `self_actor`). Being named so opens nothing to him (`acted_on`, `decisions`). `Chain.people` says who of the named can still take a step (T-0236) | `tests/approvals_db.rs::a_chosen_person_who_cannot_take_the_step_is_named` |
| 34 | AREA_MANAGER, BUSINESS_UNIT_MANAGER and GROUP_MANAGER ask only their own manager; of several groups the oldest with a main manager who can approve; extra managers of a group never (T-0236 G7a) | `backend/crates/people/tests/department_head_db.rs::the_managers_of_area_business_unit_and_group_decide`, `…::of_several_groups_the_oldest_with_an_able_manager_answers` |
| 35 | `my_approvals` lists only what the caller may open: the inbox rule, or a decision of a person by him or in his name; a system row that names him does not count. `bulk_refusal` and `approve_refusal` only on what waits (T-0298) | `tests/approvals_db.rs::my_approvals_hold_what_waits_and_what_i_decided` |
| 36 | `requester_work` (department, location, kind of job) is null for the person the request is about when somebody else sent it (T-0298) | `backend/crates/people/tests/department_head_db.rs::a_request_says_where_its_sender_works` |
| 37 | A removed chain (`removed_at`) is off for good: not listed, chosen, changed or copied; a request sent on it goes on. The last active chain without conditions of a type is never removed. A copy is made switched off and checked like a new chain. What modules hang on a chain follows through `ChainPart` (T-0236) | `tests/approvals_db.rs::a_path_is_copied_and_removed`, `backend/crates/tasks/tests/company_tasks_db.rs::a_copied_path_brings_its_tasks_and_a_removed_one_gives_them_up` |

## 4. How to change X safely
**Add a built-in request kind.** One descriptor in `src/kinds.rs` (money, pay facts, condition facts, record type, task
event, decision job) and its typed facts in `src/fact_catalog.rs` (`BUILTIN_FACTS`, same keys, same order); its `BuiltinType` + `ensure_builtin_type` in its module; a new module also registers its decision
handler in `bins/worker`. The descriptor tests (`kinds::tests`, worker `every_kind_is_the_one_its_module_wires`) fail on a
gap. Still per kind outside the list (T-0234 slice 1 left them): `task_brief::SHOWN`, the printed fact words in
`reports::request_print`, and the web's money list. **Add a condition fact.** A module fact: the kind's `condition_facts` + its row in `fact_catalog::BUILTIN_FACTS` (a CODE with words in `reports::request_words::CODES`). An employee fact: `fact_catalog::EMPLOYEE_FACTS` + people `groups::resolve::condition_facts`; only what an employee group may read (no nationality, sex, religion, wage, health without counsel). **Add an operator or a fact type.** Extend the enum in `condition.rs` + its parser + a table test; never add string
expressions. **Add an actor kind.** Extend `StepActor`, `validate_steps`, `engine::resolve`. **Plug in the people
module.** Implement `OrgDirectory` there and inject it in `bins/api/src/routes/approvals.rs::engine` and
`bins/worker/src/main.rs::registry`; add the `subject_ref` FK in the people migration.

## 5. Guarding tests
`cargo test -p approvals` (unit + `tests/approvals_db.rs`, real PostgreSQL via `TEST_DATABASE_ADMIN_URL`), the api
permission matrix, the db crate catalog/isolation suites and `tests/isolation`.

## 6. Dependents / known limits
- `bins/api` (`/v1/approvals/*`), `bins/worker` (timeout job). Owning modules subscribe to the events.
- Limits (later cards): Jisr mirror (read-only `source = JISR`), SLA alerts / "Today" items, working-day SLAs,
  company-defined form payload, a company switch for deciding in bulk, per-company `delegation_allowed` setting, inbox does not filter role
  pools by scope (decide does).
