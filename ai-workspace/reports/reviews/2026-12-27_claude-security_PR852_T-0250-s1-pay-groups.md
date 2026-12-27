## claude-security review — PR #852 (T-0250 S1 pay groups, migration 0110) — **APPROVE**

Posted as PR comment 8124120265. Reviewer: claude-security. Card: T-0250 S1. One round, read-only (no local builds).

Head reviewed: `d6e43a34`. One round. No blocker (isolation / auth / PII / data loss). claude-db reviews the 0110 SQL separately.
CI: `isolation` green; `rust-test (1)/(2)` red only on `versions_are_a_gapless_sequence_from_one` and `migrate_bin` (0107-0109 still open PRs, as the migration header says). The approval assumes green once those merge.

### What I checked and how it holds

**1. Tenant isolation of the new tables.**
- `payroll_pay_groups` and `payroll_pay_group_members`: `tenant_id NOT NULL`, RLS ENABLE + FORCE (FORCE on groups set after the backfill, in the same migration), `tenant_isolation` policy with USING + WITH CHECK on `app.tenant_id`. No DELETE grant. Column-scoped INSERT/UPDATE grants; `tenant_id` is not updatable.
- Every FK is composite with `tenant_id`: group -> `legal_entities (tenant_id, id)`; member -> `payroll_pay_groups (tenant_id, legal_entity_id, id)` and `employees (tenant_id, id)`; run -> `payroll_pay_groups (tenant_id, legal_entity_id, id)`. So a group of another legal entity, or of another tenant, cannot be referenced.
- No SECURITY DEFINER function. The new trigger functions are invoker rights with a fixed `search_path`; `payroll_runs_attach_group` inserts the default group under the caller's RLS (WITH CHECK holds).
- The NO FORCE windows on `legal_entities` / `payroll_runs` and the disabled run triggers are inside the migration only (0033 pattern) and are switched back on before it ends.
- Registry: both tables are in `tests/isolation` `TENANT_TABLES` and in the db-crate list (144 -> 146). Four new FK probes (`payroll_runs_pay_group_fk`, `payroll_pay_groups_legal_entity_fk`, `payroll_pay_group_members_group_fk`, `payroll_pay_group_members_employee_fk`) with a B pay group in the fixture. `isolation` job is green.

**2. Tenant binding in every query.** Every new query in `pay_groups.rs`, and the changed ones in `runs.rs`, `trial.rs` and `month_order.rs`, binds `tenant_id = $1` from `tx.tenant()` inside `begin_tenant`, on top of RLS. `run_of_month` joins groups on `tenant_id` too. `ever_locked` moved from legal entity to `pay_group_id`, still tenant-bound.

**3. Another company's ids.**
- `pay_group_id` of another tenant on PATCH, `/members` and `/runs`: `find()` (RLS + tenant bind) returns nothing -> 404, the same as an unknown id. On the run list a foreign `pay_group_id` simply gives an empty list (no oracle).
- `employee_id` of another tenant on `/members`: `employees_for_period` is tenant- and legal-entity-bound -> **400 `employee_id` NOT_IN_LEGAL_ENTITY**, not 404. That is the same answer as an unknown employee or one of another legal entity of the same company, so it leaks nothing. I accept it; the brief asked for 404, so it is a note, not a blocker (s852-1).
- The right is checked before any lookup in every handler, so a caller without the right cannot probe for ids either.

**4. Rights.** List = `payroll.run.read`; create, PATCH, place, run = `payroll.run.manage`. That is the same pair as `GET` / `POST /v1/payroll/runs`. The matrix has five new cases with the same role sets as the run list (HR) and the run create (ADMINS), and the "every documented operation" test covers them. Group-scoped reach is deferred (orch accepted). Payroll rights stay company-wide, scope ALL.

**5. Audit.** `payroll.pay_group.create`, `payroll.pay_group.update` (before and after), and `payroll.pay_group.place_member` (before = old group, after = new group + `from_month`) are written in the same transaction. A run of a group goes through `runs::create_for` / `trial::create_for` and keeps `RUN_CREATED`, now with `pay_group_id` in `after`.

**6. PII.** The error texts are fixed strings. The only detail is `opened_month:<YYYY-MM>` + run status. Audit payloads hold uuids, the month and group names, with no employee names or salaries. `query_failed` labels are static. Nothing new is logged.

### Not blocking — rows s852-1..7 in T-0116 (records PR to follow)
- s852-1: foreign/unknown employee on `/members` -> 400 NOT_IN_LEGAL_ENTITY (uniform, no oracle). Decide 404 vs 400 and add an explicit cross-tenant test (B's group -> 404 on PATCH/members/runs; B's employee -> same answer as unknown).
- s852-2: the "no member row for a month a run already covers" rule lives only in the service, under the per-entity advisory lock. `runs::create_for` takes that lock only after its INSERT, so a placement can commit while a new run of the old group is uncommitted. The crew is read at calculation time, so the effect is only who the DRAFT run pays (no double pay), but there is no DB backstop. Take `hold_month_order` before the run INSERT, and/or add a trigger on the members table.
- s852-3: the DB does not check that a member's `legal_entity_id` is the employee's legal entity (only the service does), and `UPDATE (legal_entity_id)` is granted. Drop `legal_entity_id` from the UPDATE grant or add a trigger/check.
- s852-4: `GET /v1/payroll/pay-groups` (read right) writes: `ensure_defaults` INSERTs default groups. This is harmless, but a GET with writes. Consider making the defaults at legal-entity creation instead.
- s852-5: `app_worker` has INSERT/UPDATE on `payroll_pay_group_members`, but only the API places people. Drop the worker's member write grant (least privilege), as with s833-4.
- s852-6: placement audit uses `entity_type` `payroll_pay_group` with the group as the entity. A per-employee history needs a JSON search. Consider `entity_type` `payroll_pay_group_member` (or the employee as the entity).
- s852-7: group-scoped reach is deferred to its own card (orch accepted). Until then, anyone with `payroll.run.manage` can create and run any group.

Verdict: **APPROVE** @ `d6e43a34`.
