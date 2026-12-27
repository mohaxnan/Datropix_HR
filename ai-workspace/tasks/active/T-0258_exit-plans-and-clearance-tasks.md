# T-0258 — Exit plans and clearance tasks

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Exit (reference parity, capture 2026-12-24) |
| Deliverable | The company builds its own exit plans; clearance tasks run in order or in parallel and reach the right person |
| Role | claude-backend → claude-web (claude-db for each migration) |
| Owner | claude-backend (S1 server) |
| Status | ACTIVE — S1 server part 1 in REVIEW (PR #867), migration 0113 (claude-db sign-off pending); S1 part 2 (changes on one case), S1 screen, S2-S4 open |
| Priority | P1 (S3 is P2) |
| Size | L (4 slices) |
| Depends on | T-0148 A3 (task rules, built in T-0199), T-0152 S3 (clearance gate), T-0240 (groups), T-0154 (loans); S2 "area head" needs T-0249 S2; S3 needs T-0209 (richer task rules) |
| Reviewer | claude-qa (each slice) |
| Branch | task/T-0258-<slice> |
| Created / Started / Done | 2026-12-24 / 2026-12-27 / — |

evidence: private repo, indexed in its README.md

## Goal
Today one seeded exit plan exists as task rules. After this card the company keeps several exit plans, each for the
people it applies to, and edits them in a builder; a single exit case can be adjusted; clearance tasks run in the order
the company sets and are assigned by role in the org structure, with a warning when nobody suitable holds the role.

## Slices (each slice = one PR; server first, then screen)

### S1 — exit plans
- Several plans, each with: name, who it applies to (everyone / chosen employees / groups), an ordered list of tasks,
  state draft / published, and "duplicate". The most specific published plan that fits the employee is used; one default.
- Per exit case: HR may add an ad-hoc task, remove or reassign a planned one, or choose "no plan", each with a reason.
- A plan edit affects cases opened after it; open cases keep the tasks they have.

### S2 — clearance tasks and assignee roles
- Run order per plan: all in parallel, or in sequence (a task opens when the one before closes).
- Tasks per custody asset type (one clearance task for each type the employee holds), with a start trigger and an
  offset in days (for example "5 days before the last day").
- Assignee by org role: head of the employee's unit, of his work location, of his area, manager of a group, a named role
  pool, or the employee himself.
- Assignee health: a list of plan tasks whose role resolves to nobody, to the leaving employee himself, or to someone
  inactive; shown on the plan and on the case before the tasks open.
- Three classes of plan task (added 2026-12-25): system clearance tasks with a fixed key (custody return, loan
  settlement, access closure), the company's own clearance tasks, and additional tasks. The first two gate the
  settlement (T-0152 S3); additional tasks never do. Each system task has its own doer setting.
- A role assignee is resolved for each case when its tasks open, and the case shows who it resolved to.

### S3 — more triggers, templates and payment tasks (P2)
- Trigger events "clearance closed" and "settlement paid"; ready task templates the company can add to a plan.
- Typed payment tasks (settlement, expense, trip, ticket) that carry the amount and close with a payment reference.

### S4 — guided clearance page per leaver (added 2026-12-26; P1)
- One page per leaver where HR sees everything still tied to the person and settles it before the exit: for example
  company assets to take back (a damaged or missing asset can carry a cost that is deducted from the settlement), and
  open items in other modules that must be closed or handed to someone else. The exact sections and their order are
  for the card spec (claude-ux).
- The page ends with what still blocks the exit and why. Access to each part follows the reader's rights.
- The page is read-only once the exit case is closed or cancelled; the server refuses changes, not only the screen.

### S1 as built (server part 1, 2026-12-27) — decisions a later slice must know
- **A plan is a task rule plus one row.** The name, the ordered lines and the escalation of a plan are a `task_rules`
  row on event `EOS_CASE_OPENED`; `exit_plans` (migration 0113) adds the audience, the state and the default mark.
  So a plan is validated, run, logged and frozen per run by the same code as every rule, and what S2 / S3 add to a
  line (run order, start trigger, assignee by org role, task class) is added once, in `TaskRuleLine`.
- **The audience is the shared one** (`approvals::audience::Audience`: legal entities, org units, roles, employee
  groups, months of service, named people in and out). "Everyone / chosen employees / groups" of the card are three
  uses of it; a company may also aim a plan at an entity or a unit without new code.
- **Which plan** (`tasks::exit_plans::choose`, one function for the engine and for `GET /v1/exit-plan-match`): a
  PUBLISHED plan that names the leaver, else one whose rules admit him, else one for everyone, else the default.
  Among equals the default wins, then the oldest plan. No plan = no tasks (nothing is seeded).
- **States**: DRAFT → PUBLISHED → DRAFT, any → ARCHIVED, ARCHIVED → DRAFT. Never deleted (runs and tasks name the
  rule). A plan that leaves PUBLISHED loses the default mark. "Duplicate" makes a DRAFT copy.
- **Start and end**: `eos::exit_cases::confirm` publishes `record.state_changed` for the settlement with state
  `EXIT_CONFIRMED`, `source_ref` = the case and `employee_id` = the leaver; a cancel of a confirmed case publishes
  `EXIT_CANCELLED` with `cancelled: true`. The tasks hang on the settlement (record `EOS_SETTLEMENT`) and name the
  case as their source, so one run per case and plan, and the settlement gate of T-0152 S3 finds them by either.
- **No approver or doer is fixed**: every line names its own assignee; nothing in the code picks a manager or HR.
- **Permission**: `tasks.rule.manage` («automatic task rules and plans»). A separate right for exit plans is a
  one-line change in `exit_plans.rs` plus a catalog row, if the Owner wants it.
- **Refused on a plan line for now** (400 NOT_ALLOWED, so nothing is silently skipped at every exit): `after`
  (S2 run order), `condition`, `termination_reasons`, `contract_types` and `result_to` (they need facts of the
  exit case in the event), assignee LAST_APPROVER / REQUESTER (an exit has neither).
- **Nothing here waits for a lawyer.** Which tasks hold the settlement (S2 classes, T-0152 S3 gate) is company
  configuration; `blocks_settlement` is stored on a line and read by nobody yet.

### S1 — what is still open
- **Server part 2 — one case**: HR adds an ad-hoc task, removes or reassigns a planned one, or chooses "no plan"
  (or another plan) for one exit case, each with a reason and audited; the case answers which plan it ran on.
  Needs a small table (the choice per case, read by `choose` before the audience) and the decision of T-0152
  "to decide (a)". AC 2 of S1 is not met yet.
- **Group in use**: a group named by a plan's audience can still be deleted (it then admits nobody and the leaver
  falls to the default). Add `GroupUseKind::ExitPlanAudience` + a `GroupUseSource` in the tasks crate once the
  people files are free (T-0240 active, T-0250 #852 adds a kind in the same enum).
- **Screen** (claude-web): the plans list and builder under settings, publish / default / duplicate, the match
  preview; mocks and ar / en texts. The contract and the client are ready.

## Scope
- In: the four slices; the settlement gate of T-0152 S3 reads the clearance tasks of this card.
- Out (do NOT do here): the exit case fields and settlement lines (T-0259); handover of responsibilities (T-0152 S4);
  the exit tracker list (T-0152 S6); onboarding plans.

## Files / areas locked
- `backend/migrations/` (new migration per slice; number reserved by claude-orch)
- `backend/crates/tasks/**`, `backend/crates/eos/**`, `backend/crates/custody/**` (S2 read only), their routes under `backend/bins/api/src/routes/`
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/eos/**`, `web/src/modules/tasks/**`, mocks and i18n files

## Acceptance criteria
- [ ] S1: two published plans for different groups: each leaver gets his plan's tasks; an employee in neither gets the default.
- [ ] S1: an ad-hoc task and a removed task on one case are audited with the reason and do not change the plan.
- [ ] S2: in sequence mode task 2 opens only when task 1 closes; in parallel all open at once.
- [ ] S2: an employee holding two asset types gets one clearance task per type; none when he holds nothing.
- [ ] S2: a role that resolves to nobody (or to the leaver) is listed as a warning and the task goes to the fallback pool.
- [ ] S2: an open additional task does not hold the settlement, an open system or own clearance task does; the same plan on two cases resolves "head of his unit" to two different people.
- [ ] S3: "settlement paid" starts its tasks once; a payment task cannot close without a reference.
- [ ] S4: an asset returned damaged with a cost marked for deduction shows as a deduction line on the settlement; a closed case refuses every change (server test); a reader without the right for a part does not see it.
- [ ] The existing seeded plan keeps working for companies that change nothing; isolation test and RLS for each new table.
- [ ] Contract first, client regenerated, ar / en in step, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- Test command + result: S1 server part 1 — nothing was compiled or run on this machine (under 1 GB RAM free: cargo,
  npm test and tsc are CI only). `rustfmt --edition 2024 --check` on every touched Rust file: clean.
  `npm --prefix contracts/tools run generate`: client regenerated. CI results: in the log below.
  Tests written: `backend/crates/tasks/tests/exit_plans_db.rs` (5 DB tests: AC S1-1 two groups + default, named beats
  group, default for the others; a plan edit reaches later cases only + cancel ends the tasks + a plan taken back is
  not used; states / default / duplicate / stale version / audit without names; refusals + the rules API leaves the
  exit event to the plans; 403 for officer / manager / employee on all 8 calls + another company sees nothing),
  4 unit tests in `tasks/src/exit_plans.rs`, the outbox events in `eos/tests/exit_cases_db.rs`, permission matrix
  rows, isolation registry (`public.exit_plans` + 2 FK probes), `TENANT_TABLES`, restore-drill seed.
- Not verified: AC S1-2 (not built: part 2); the screen; a real exit case driving the worker end to end in one test
  (the eos test proves the events, the tasks test proves what the engine does with them).
- Screenshots / logs:

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-27). Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): S2 gained the three task classes and the per-case resolution of role assignees, from the deep read of 2026-12-25. Docs only; nothing built or run.
- 2026-12-26 claude-research (for claude-orch): S4 (guided clearance page per leaver, step rights, read-only when closed) added from round 3 of the capture read. Size stays L. Docs only; nothing built or run.
- 2026-12-27 claude-backend: claimed on claude-orch's brief (the cards it depends on are in review / active, their
  code is on main). Checked first: no earlier PR for this card; T-0152 S3 and T-0148 A3 never built the exit plan, so
  nothing was seeded ("the existing seeded plan" of the goal does not exist in code). Built S1 server part 1 on
  branch task/T-0258-s1-server: migration 0113 `exit_plans` (0110-0112 are open PRs; gapless red until they merge;
  stripped sha256 `40ea5b78724344a0dac669930b1def3522ec651b3e4c2d870e31d85ba41e4081`), `tasks::exit_plans`,
  8 operations under `/v1/exit-plans` and `/v1/exit-plan-match`, the engine start / cancel, the two events of
  `eos::exit_cases`. Card → active/. Decisions and what is open: section "S1 as built".
- 2026-12-27 claude-backend: PR #867 opened. main merged in after #852 (0110) landed; AREA.md rows kept in order.
  Not compiled locally (machine limit); CI is the first compiler. Needs claude-db sign-off on 0113 and claude-qa review.
- 2026-12-27 claude-backend: CI round 1 on PR #867 found three things, fixed: the db fixture table count (148), two
  error labels the static scan read as a session-level SET, and a real one from the DB test: the shared audience reads
  "names only, no rule" as everyone, so a plan that named one person reached all. For exit plans a names-only plan is
  for the named people alone (`fit`, unit + DB test). Remaining reds expected: the gapless migration tests (0111, 0112
  are open PRs).
- 2026-12-27 claude-backend: CI on db3dc890: all green except the two gapless migration tests. main merged in again
  after 0111 landed (AREA.md and notebook conflicts only); 0112 is still an open PR, so the gapless tests stay red.
- 2026-12-28 claude-backend: main merged in after 0112 (#865) landed: conflicts only in AREA.md (rows kept in number
  order, 0112 then 0113) and the notebook (both sides kept). No code, contract or migration change beyond the merge;
  the regenerated client is identical to the merge result; `TENANT_TABLES` stays 148 (0112 adds no table). First local
  compile of this slice (new machine): fmt and clippy clean, contract check clean, the tasks / eos / db catalog /
  db isolation / permission matrix tests and both gapless migration tests pass, isolation suite passes. The full
  workspace run was stopped part way for machine load; CI does the full run. Details in the daily report of 2026-12-28.
