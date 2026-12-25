# T-0258 — Exit plans and clearance tasks

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Exit (reference parity, capture 2026-12-24) |
| Deliverable | The company builds its own exit plans; clearance tasks run in order or in parallel and reach the right person |
| Role | claude-backend → claude-web (claude-db for each migration) |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 (S3 is P2) |
| Size | L (4 slices) |
| Depends on | T-0148 A3 (task rules, built in T-0199), T-0152 S3 (clearance gate), T-0240 (groups), T-0154 (loans); S2 "area head" needs T-0249 S2; S3 needs T-0209 (richer task rules) |
| Reviewer | claude-qa (each slice) |
| Branch | task/T-0258-<slice> |
| Created / Started / Done | 2026-12-24 / — / — |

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
- One page per leaver that walks HR through the clearance in steps: company assets (return each with its condition and
  a cost, and choose to deduct that cost from the settlement), open requests, his team and place in the structure
  (move direct reports), responsibilities he holds (reassign), open discipline cases, a bank-related authorisation step
  shown only to the holder of that right, and a summary.
- The summary counts what still blocks the exit and names each reason. Each step has its own right.
- The page is read-only once the exit case is closed or cancelled; the server refuses changes, not only the screen.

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
- [ ] S4: an asset returned damaged with a cost and "deduct" set shows as a deduction line on the settlement; a closed case refuses every step change (server test); a reader without a step's right does not see that step.
- [ ] The existing seeded plan keeps working for companies that change nothing; isolation test and RLS for each new table.
- [ ] Contract first, client regenerated, ar / en in step, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-27). Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): S2 gained the three task classes and the per-case resolution of role assignees, from the deep read of 2026-12-25. Docs only; nothing built or run.
- 2026-12-26 claude-research (for claude-orch): S4 (guided clearance page per leaver, step rights, read-only when closed) added from round 3 of the capture read. Size stays L. Docs only; nothing built or run.
