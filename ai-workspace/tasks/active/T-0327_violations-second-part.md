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
- Small additions: `backend/crates/tasks/src/{rules,engine}.rs`, `backend/crates/tenancy/src/settings.rs`, `backend/crates/payroll/src/inputs.rs`,
  `backend/bins/api/src/routes/{approvals,tasks}.rs`, test registries

## Acceptance criteria
- [ ] One rule decides both the repeat count and the state EXPIRED; rows from before keep 180 days; no money changes.
- [ ] A company adds, renames, orders and switches off severities; what holds one keeps it.
- [ ] With telling by a task he gets no notice of the charge, his days run from the telling, no approval comes before, and nothing is said of a
      report that waits.
- [ ] Tenant isolation of the new table and the permission matrix of the new endpoints.

## Evidence
- Migration 0191, file sha256 `7375a75088e6d0228136e93c80345cdfcd7f17279a8205ac4b3d1eabdb630c42`, signature pending. Applied after 0001 to 0189 to an empty PostgreSQL 17.12; dump and
  restore give the same text; the trigger, the grants and the restore drill seed were run; the statements of the crate prepare as `app_user`.
- Rust has not been compiled or run locally (disk): the first CI run does it.

## Open points
- q0327-1: an approved money penalty that no run took yet is still taken after the violation expired.
- q0327-2: when the HR role that gets the task holds the employee himself, no task opens; HR sees `tell_by_task` without `told_at`.
- q0327-3: a severity the company added shows its code, not its name, on printed requests and in request names.
- q0327-4: rollout: see 0191 in `backend/migrations/AREA.md`.
