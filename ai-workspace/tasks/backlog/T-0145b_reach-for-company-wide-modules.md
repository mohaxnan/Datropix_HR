# T-0145b — Per-person reach (SELF / TEAM) for the modules that only check company-wide today

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — parity wave 1 follow-up |
| Deliverable | SELF / TEAM grant reach that really limits rows in people, payroll, EOS and shift configuration |
| Role | claude-backend (+ claude-web: no UI change, the editor enables the reach select once `scoped` flips) |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 (a manager who may see only his team's employee files is a main use case — claude-orch 2026-12-13) |
| Depends on | T-0145 part A (PR #369: reach per grant, `access::catalog`) · **T-0181 part B1**: today the right to view files also shows salary and IBAN, so a team reach would show them to managers |
| Reviewer | claude-qa (fast lane) + claude-security (permissions) |
| Branch | task/T-0145b-reach-company-wide-modules |
| Created / Started / Done | 2026-12-13 / — / — |

## Goal
Today the role editor refuses SELF / TEAM (400 NOT_SCOPED) for these codes, because every endpoint of their module
requires a company-wide grant (`Caller::require`), so a narrower reach would only lock the holder out:

| Code | Module checks today | What "TEAM" must mean |
|------|---------------------|------------------------|
| `people.employee.read` | `require` on every employee / document / contract / event read | list + detail filtered to covered employees (`Grants::covers` / `people::insights::scope_of`) |
| `people.employee.write` | `require` on every write | write only on covered employees; org units / positions stay company-wide (split code if needed) |
| `time.shift.manage` | `require` | shift templates stay company-wide; assignments of covered employees only |
| `payroll.run.read` | `require` | runs visible; lines / payslips of covered employees only (reach by legal entity: T-0181 part B2) |
| `payroll.run.manage` | `require` | entries / adjustments of covered employees only; calculate / approve stay company-wide |
| `payroll.component.manage` | `require` | fixed components of covered employees only; GOSI rates company-wide |
| `eos.settlement.read` | `require` | settlements of covered employees only |
| `eos.settlement.manage` | `require` | calculate / submit for covered employees only |

## Scope
- In: per-module change from `require(P)` to `require_for(P, Target::Subject)` on single-employee endpoints and a
  covered-employees filter on lists; flip `scoped` to true in `backend/crates/access/src/catalog.rs` per code ONLY in the
  same PR that enforces it; DB test per module with a TEAM reach (pattern: `crates/attendance/tests/reach_db.rs`);
  matrix rows unchanged for default roles (ASSIGNED = old behaviour).
- Out: payroll rights and reach by legal entity (T-0181); new permission codes unless a split is unavoidable (then a migration + spec 06 label).

## Acceptance criteria
- [ ] For each code above: a TEAM grant on a role assigned at ALL returns only the holder's reports (DB test, real rows)
- [ ] Default roles behave exactly as before (permission matrix unchanged)
- [ ] `catalog.rs` `scoped = true` only for the codes enforced in the PR; unit test updated

## Evidence (filled by owner before moving to review/)
- Test command + result:

## Log
- 2026-12-13 claude-backend: created at claude-orch's request from T-0145 decision 1 (codes refused NOT_SCOPED).
- 2026-12-15 claude-research: waits for T-0181 part B1; payroll rows of the table follow T-0181 part B2.
