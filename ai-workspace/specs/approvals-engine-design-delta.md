# DESIGN DELTA — Request & approval engine (T-0113 step 1)

> Status: FOR REVIEW (built in the same PR — Owner direction 2026-12-11 via claude-orch: whole feature end to end,
> one PR, keep it simple: RLS + permission checks + history) · Author: claude-backend · 2026-12-11 · Card: T-0113
> Base: `specs/approvals-engine.md` (APPROVED v1.0, Owner 2026-12-07). This note covers ONLY what the spec leaves
> open or what the build needs to decide. Where this note and the spec disagree, the spec wins until the Owner signs
> this delta. Reviewers: claude-qa + claude-security (new RLS tables + permissions), Owner sign-off (PROTOCOL §7).
> Engine = a PostgreSQL state machine (T-0101: no Camunda/Temporal). Timers and effects use the merged `jobs`
> crate (T-0110): `jobs::enqueue` with a start time, `jobs::publish` for the outbox.

---

## D1. Scope of T-0113

IN: request types (built-in + company-defined, on/off), chains with priority + safe conditions + fallback, ordered
steps (PERSON / ROLE / DIRECT_MANAGER L1..L3 / DEPARTMENT_HEAD), decisions (APPROVE / REJECT / RETURN), cancel,
resubmit after RETURN, timeouts (ESCALATE / AUTO_SKIP / DELEGATE) via jobs, delegations with a date window,
append-only history (per request + per actor), `request.approved` (+ rejected / cancelled) via the outbox in the
deciding transaction, permission + scope checks, audit of config changes, decisions and delegations, API.

OUT (later cards, named in the card log): Jisr mirror (spec §6 last bullet, §8, §12 "mirrored read-only") — the
schema reserves `source` + `external_ref` so the mirror needs no migration of existing rows; SLA alerts / "Today"
items (§9, `alerts` crate); the editor screens (§4, claude-web); bulk approve (endpoint later, setting now);
company-defined form payload storage (D9); working-day SLAs (calendar days now, D6).

## D2. Where the engine sits and what it may call

`approvals` is a layer-2 crate (module-boundaries.md). It depends on `kernel`, `db`, `access`, `audit`, `jobs`,
`tenancy` only. It must NOT call `people` (layer 3, not built yet), so everything it needs about people is a
**port** (dependency inversion, same pattern as `access::ChangeLog`):

```rust
pub trait OrgDirectory: Send + Sync {
    /// Membership of the n-th line manager of `subject` (1 = direct manager). None = no such manager.
    fn line_manager(&self, tx, subject: SubjectRef, level: u8) -> Future<Option<MembershipId>>;
    /// Membership of the nearest department head up the tree who can approve and is not `excluded`
    /// (requester, subject). None = nobody (T-0171).
    fn department_head(&self, tx, subject: SubjectRef, excluded: &[MembershipId]) -> Future<Option<MembershipId>>;
    /// The membership that IS the subject (an employee with a login), if any — used for self-approval checks.
    fn membership_of(&self, tx, subject: SubjectRef) -> Future<Option<MembershipId>>;
    /// Values of catalog fields `employee.*` for conditions (codes / numbers / dates only, no names).
    fn facts(&self, tx, subject: SubjectRef) -> Future<Facts>;
}
```

- `SubjectRef` = an opaque UUID (the employee the request is about). Until `people` exists there is no FK; the
  `people` card adds `FOREIGN KEY (tenant_id, subject_ref) REFERENCES employees (tenant_id, id)` in its own
  migration. Isolation is not weakened: approvals never joins on `subject_ref`, it only passes it to the port.
- The composition roots (api, worker) inject the implementation. Until `people` lands: `NoOrgDirectory`
  (every lookup = None, `membership_of` = the requester when the request is "self") → every RELATIVE step falls
  back to HR_ADMIN (D5). Tests use `testing::FakeOrgDirectory`.
- Actors are **memberships** (`user_memberships.id`, the in-tenant identity of `access::Principal`), never
  `users.id`: a person acts per company (ADR-0002 A1.4).

## D3. Chain selection (spec §5 "highest-priority active chain whose condition matches")

- Per request type: chains have a unique `priority` among ACTIVE chains (DB partial unique index), higher wins.
  Ties are therefore impossible, not resolved at run time.
- A chain with `condition = NULL` matches everything. That is the **fallback** chain. Recommended (editor
  warns, not enforced): one fallback per type at the lowest priority.
- No active chain matches → submit fails `422 VALIDATION_FAILED` with field error `request_type` / code
  `no_matching_chain`; nothing is written. (No implicit "auto-approve": approval by nobody is never a default.)
- A chain must have 1..20 steps; step orders are 1..n without gaps (checked by the service when a chain is
  activated; a DB check keeps `step_order BETWEEN 1 AND 20`).
- Selection is a pure function `select_chain(&[ChainCandidate], &Facts) -> Option<ChainId>` (unit-tested
  table-driven: priority, condition hit/miss, inactive ignored, fallback, none).

## D4. Condition language (spec §6 "small, safe expression set — no code eval")

Stored as `jsonb`, parsed with serde into a closed Rust enum — there is no interpreter, no string parsing, no eval:

```json
{"all": [ {"field": "request.amount_halalas", "op": "gt", "value": 500000},
          {"any": [ {"field": "employee.grade", "op": "in", "value": ["G7", "G8"]},
                    {"field": "employee.legal_entity_id", "op": "eq", "value": "…uuid…"} ]} ]}
```

- Nodes: `all` (AND), `any` (OR), leaf `{field, op, value}`. No NOT (use `ne` / `not_in`), no functions, no
  arithmetic. Limits: depth ≤ 4, ≤ 50 leaves, `in` lists ≤ 100 values, strings ≤ 200 chars (checked at save).
- Operators: `eq ne lt lte gt gte in not_in is_set is_not_set`.
- Field catalog (typed, fixed in code): `employee.*` (via `OrgDirectory::facts`) and `request.*` (the facts the
  submitting module passes, D9). Types: `text` (codes/ids), `integer` (counts, days, money in halalas — never
  float), `bool`, `date` (civil `YYYY-MM-DD`). Unknown field or op/type mismatch → refused when the chain is
  SAVED (422 with the JSON path), so a stored condition is always well-typed.
- Evaluation: a fact that is absent → every leaf on it is false except `is_not_set` (no error, no guess).
  Comparison of integers is exact; dates compare as civil dates; text compares byte-wise (codes, not names).
- Reuse check (T-0101): JSONLogic crates evaluate an open operator set incl. arithmetic/`var` paths; the closed
  enum is smaller than the glue around them and is the "no eval" guarantee itself. Decision: own ~200-line AST.

## D5. Chain snapshot at submit + actor resolution

1. **Snapshot**: on submit, in the same transaction, the selected chain's steps are COPIED into
   the request's `steps` (order, actor spec, SLA days, on-timeout) with `chain_id` + `chain_version` on the
   request. Later edits of the chain (new version, deactivate) never touch running requests. The chain row keeps
   a `version` that increments on every change of its steps or condition; history reads the snapshot, so the
   timeline is exact years later.
2. **Actor resolution is lazy**: a step's actor is resolved when the step becomes ACTIVE (not at submit), so a
   manager change between step 1 and step 2 is honoured; the resolved actor is written on the request (active step)
   (`assignee_membership_id` or `assignee_role_id`) and never re-resolved, except by ESCALATE/DELEGATE (D6).
   - PERSON → that membership (must be active in the tenant, else → fallback).
   - ROLE → the role; ANY active member holding that role with a data scope covering the subject may decide
     (checked at decision time via `access`).
   - DIRECT_MANAGER level n (1..3) → `OrgDirectory::line_manager(subject, n)`.
   - DEPARTMENT_HEAD → `OrgDirectory::department_head(subject, excluded)`.
3. **Fallback** (spec §6 "missing actor → escalate to HR_ADMIN"): no actor, inactive actor, or the actor IS the
   requester or the subject (`membership_of`) → the step is assigned to the system role `hr_admin`; history
   gets an `ESCALATE` row with reason `no_actor` / `self_actor`.
4. **Self-approval is impossible** (service): the requester's and subject's memberships may never decide,
   whatever the assignment (person, role pool or delegation). If the ONLY members of `hr_admin` are excluded,
   the step goes to `owner` (no silent approval). (A DB trigger on the history was considered and left out to keep
   it simple; listed on the hardening backlog.)
5. Identical consecutive actors are NOT auto-merged (an explicit decision per step is the audit trail).

## D6. Timeouts (spec §3 on-timeout) — one job per active step

- When a step becomes ACTIVE with `sla_days > 0`, the engine enqueues (same tx) a job
  `approvals.step.timeout` {request_id, step_id, activation} with start = `activated_at + sla_days × 24 h`
  (calendar days; working-day SLAs need the time/calendar module → later card), `Retry::UpTo(5)`.
- `activation` is a counter on the request, incremented on every (re)assignment. The handler locks the
  request row, and does nothing unless the step is still ACTIVE with the same `activation` → idempotent, and a
  decided/reassigned step never fires late (jobs README: handlers must be idempotent).
- ESCALATE → assignee := the next manager ABOVE the current assignee in the subject's manager chain → else
  `hr_admin` (when it has an eligible member and is not already the assignee) → else `owner`; an `owner`
  assignment stays where it is. New activation + new timeout job. History: `ESCALATE` by system.
- AUTO_SKIP → step SKIPPED, history `SKIP` by system, next step activates (or the request is APPROVED if it was
  the last step — skipping the last step still emits `request.approved`; a chain whose every step is AUTO_SKIP
  is allowed only with an Owner-visible warning in the editor).
- DELEGATE → assignee := the current assignee's active delegate (D7) → else behaves like ESCALATE. History:
  `DELEGATE` by system with `to_membership_id`.
- Tests use `kernel::FakeClock` + the job handler called directly (no wall-clock sleeps).
- `sla_days = 0` → no timeout job.

## D7. Delegation model

Table `approval_delegations`: `from_membership_id`, `to_membership_id`, `starts_on DATE`, `ends_on DATE`
(inclusive, civil dates in the tenant's time zone — default Asia/Riyadh, `tenancy` setting), optional
`request_type_id` (NULL = all types), `revoked_at`, `created_by`.

- Effect at DECISION time: a member may decide a step assigned to X if a non-revoked delegation X → member
  covers today's civil date (tenant zone) and the request type. History records both
  `actor_membership_id` (who clicked) and `on_behalf_of_membership_id` (X). The step is NOT reassigned, so X can
  still act himself (delegation shares, never removes, authority).
- Not transitive (A→B and B→C does not let C act for A). Overlapping delegations from the same person are
  allowed (different types / delegates); a delegation to oneself is refused (CHECK).
- Only PERSON-resolved assignments are delegable (a role pool already has many members).
- Self-approval rule wins over delegation (D5.4): a delegate never decides his own request.
- Create/revoke: the member for himself (`approvals.delegation.manage_own`), HR for anyone
  (`approvals.delegation.manage`); both audited (spec §10). No hard delete: revoke sets `revoked_at`.
- The setting `approvals.delegation_allowed` (spec §7) is a later card; today delegation is always allowed.

## D8. State machine

Request status (persisted): `IN_APPROVAL`, `APPROVED`, `REJECTED`, `RETURNED`, `CANCELLED`.
`SUBMITTED` (spec §5) is the history event `SUBMIT`; it never persists as a status because submit activates
step 1 in the same transaction.

```
submit ──▶ IN_APPROVAL ──(last step APPROVE/SKIP)──▶ APPROVED      (terminal)
               │ ──(any step REJECT)──────────────▶ REJECTED      (terminal)
               │ ──(any step RETURN)──────────────▶ RETURNED ──(requester resubmits)──▶ IN_APPROVAL (round+1)
               │ ──(requester / HR cancel)─────────▶ CANCELLED     (terminal)
RETURNED ──(requester / HR cancel)──▶ CANCELLED
```

- Allowed transitions are enforced by a trigger on `approval_requests.status` (forward-only table, like
  `job_external_actions`), so a service bug cannot reopen an APPROVED request.
- Every transition takes `SELECT … FOR UPDATE` on the request row (two approvers clicking at once: the second
  gets `409 CONFLICT` "already decided"; the `activation` the client saw is sent back and compared).
- **Resubmit** (spec §12 "RETURNED → edit → resubmit keeps history"): `round` += 1, the chain is SELECTED AGAIN
  (the edit may change the facts), a new snapshot of steps is written for the new round; old step rows and all
  history rows stay. History query orders by (round, occurred_at).
- Past steps are not rows: their decisions are history rows (APPROVE / SKIP / ...) with the step number.

## D9. What a request carries (PDPL: approvals stores no business payload)

- Built-in types belong to a module (`module` = `leave`, `loans`, …). The module owns the business record (e.g.
  the leave request) and passes `entity_ref` (its record id) + `facts` (catalog `request.*` values: codes,
  integers incl. halalas, dates — no names, no free text) to `approvals::submit`. The engine stores `facts`
  only for condition evaluation and display filters.
- Company-defined types without a module (e.g. a generic letter) can be submitted with facts only. A form
  payload that may hold personal data is a later card (`form_data` sealed with the `secrets` crate, ADR-0013,
  plus the form-schema validator).
- `comment` on decisions is free text the user typed (may name people) — stored under RLS, never logged,
  never in outbox payloads; outbox payloads carry ids and codes only (jobs crate rule).

## D10. Outbox events

Published with `jobs::publish` in the transaction that makes the request terminal:
`request.approved`, `request.rejected`, `request.cancelled`, and `request.returned` on a return (T-0185; only
payroll subscribes: it reopens the run, and the returned `payroll_run` request is never resubmitted).
Payload: `{request_id, request_type_code, module, entity_ref, round}`. Owning modules
subscribe (`Registry::subscribe`) and filter by `module`. The effect (e.g. deduct leave balance) runs in the
module's job handler, idempotent on `request_id`.

## D11. Tables (migration 0016, all tenant-owned: `tenant_id` + RLS `tenant_isolation` + FORCE RLS +
`UNIQUE (tenant_id, id)` + composite FKs; ids generated by the DB)

| Table | Key columns | Writes |
|-------|-------------|--------|
| `approval_request_types` | code (unique per tenant), name_ar, name_en, module (NULL = company-defined), enabled, submit_mode SELF/ON_BEHALF/BOTH | insert/update; no delete (disable) |
| `approval_chains` | request_type_id, name, priority (unique among ACTIVE chains of a type), condition jsonb NULL, steps jsonb (1..20 StepSpec), active, version | insert/update (version + 1); no delete (deactivate) |
| `approval_requests` | request_type_id, requester_membership_id, subject_ref, subject_membership_id, entity_ref, facts jsonb, status, round, chain_id, chain_version, steps jsonb (SNAPSHOT), current_step, assignee_membership_id XOR assignee_role_code, activation, step_due_at, submitted_at, decided_at | insert/update; trigger = state machine + frozen identity columns |
| `approval_history` | request_id, round, step, event SUBMIT/RESUBMIT/APPROVE/REJECT/RETURN/DELEGATE/SKIP/ESCALATE/CANCEL, actor_membership_id NULL (= system), on_behalf_of_membership_id, to_membership_id, to_role_code, reason code, comment ≤ 2000, occurred_at | INSERT + SELECT only (append-only: no UPDATE/DELETE grant) |
| `approval_delegations` | from_membership_id, to_membership_id, request_type_id NULL, starts_on, ends_on, revoked_at, created_by_membership_id | insert; update of `revoked_at` only |

Simplification (build): steps live as jsonb in the chain and are copied as jsonb into the request — no separate
step tables; the request row carries the ACTIVE step (`current_step`, assignee, `activation`, due time), the
history holds every past step decision. Indexes: history `(tenant_id, request_id, occurred_at)` and
`(tenant_id, actor_membership_id, occurred_at DESC)`; inbox `(tenant_id, assignee_membership_id)` and
`(tenant_id, assignee_role_code)` WHERE IN_APPROVAL. Jisr mirror columns (`source`, `external_ref`) come with the
mirror card (additive migration).

Each table: an isolation registry row (`tests/isolation`), db test `TENANT_TABLES` + seed, restore-drill seed
rows (lesson T-0109/T-0110).

## D12. Permissions (`access::PermissionDef`, default roles)

| Code | Default roles | Meaning |
|------|---------------|---------|
| `approvals.type.manage` | HR_ADMIN (OWNER holds all) | types, chains, steps (spec §2) |
| `approvals.type.read` | HR_ADMIN, HR_OFFICER, MANAGER, EMPLOYEE | module gate: every request / delegation endpoint needs it at any scope (no role, suspended → 403) |
| `approvals.request.submit` | EMPLOYEE, MANAGER, HR_OFFICER, HR_ADMIN | submit for self (any scope) |
| `approvals.request.submit_on_behalf` | HR_OFFICER, HR_ADMIN | submit for another subject (scope-checked on subject) |
| `approvals.request.read` | HR_ADMIN, HR_OFFICER | view requests in scope ("HR scope"); requester + actors always see their own |
| `approvals.request.cancel_any` | HR_ADMIN | cancel another person's request |
| `approvals.delegation.manage_own` | EMPLOYEE, MANAGER, HR_OFFICER, HR_ADMIN | own delegations |
| `approvals.delegation.manage` | HR_ADMIN | anyone's delegations |

Deciding needs NO permission code: the right to decide is "you are the step's assignee / in its role pool /
an active delegate", checked by the engine; a ROLE pool member also needs that role's scope to cover the subject.

## D13. Audit (spec §10)

In the same transaction through `audit::record`: `approvals.type.create|update`, `approvals.chain.create|update`
(before/after JSON of the chain + steps), `approvals.request.decide` (event, request id, step), and
`approvals.delegation.create|revoke`. The history table is the business timeline; the audit row is the security
trail (two purposes, both required by the spec).

## D14. Delivery

One PR (Owner direction 2026-12-11): this note + migration 0016 + `backend/crates/approvals` + worker job +
`/v1/approvals/*` (18 operations, contract block in `contracts/openapi.yaml`) + registries (db, isolation,
restore drill, permission matrix) + docs.

## D15. Open points for the Owner (defaults chosen so work continues)

| # | Question | Default taken |
|---|----------|---------------|
| O1 | SLA in calendar or working days? | Calendar days (working days need the time module). |
| O2 | No matching chain: refuse or auto-approve? | Refuse (422). |
| O3 | Last step AUTO_SKIP: approve the request? | Yes, approve + emit `request.approved` (editor warns on all-skip chains). |
| O4 | Same person on two consecutive steps: one click or two? | Two (explicit trail). |
| O5 | Delegation: shares or transfers authority? | Shares (delegator can still act). |
| O6 | Max manager level for DIRECT_MANAGER | 3. |
