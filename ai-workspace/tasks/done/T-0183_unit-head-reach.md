# T-0183 — Who may set the head of a unit: company-wide right only

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · follow-up of T-0171 (finding q401-1) |
| Deliverable | The rule is proven by tests and written down |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0171 (merged, PR #401) |
| Reviewer | claude-qa |
| Branch | task/T-0183-unit-head-reach |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-16 |

## Goal
A head of a unit is an approver. Only a role with `people.employee.write` for the whole company may set or clear one.

## Finding: the gap reported in q401-1 is not in the code
- `heads::set` calls `Caller::require`, and that means "for the whole company" (`Target::Tenant`): a grant for a team, a
  unit, a legal entity or oneself does not cover it and gets 403. It was so before T-0171 as well (T-0094, T-0145).
- Creating, editing, moving and deleting a unit, and the same for positions, use the same call. No gap there either.
- The role editor also refuses a team or self reach for `people.employee.*` (400 NOT_SCOPED, `access/src/catalog.rs`).
- So no production behaviour changed. What was missing: a test for it, and words that say it.

## Scope
In: regression tests, the rule in the doc comment and in the crate README, q401-1 corrected in T-0116.
Out: giving unit heads or team leads their own limited right to change units (T-0181 decides the matrix).

## Files / areas locked
- backend/crates/people/{src/heads.rs (comment),README.md,tests/department_head_db.rs}
- backend/bins/api/tests/permission_matrix.rs (one new test)
- ai-workspace/tasks/backlog/T-0116_hardening-backlog.md (line q401-1 only)

## Acceptance criteria
- [x] A role limited to a team, a unit, a legal entity or oneself gets 403 for set (himself, another), clear, create, edit
      and delete, and nothing changes (units and audit rows compared before and after).
- [x] The same role company-wide works, also to name oneself, and the audit row names who did it.
- [x] Permission matrix: every org-unit and position operation is refused under the four narrow scopes.
- [x] Reading: `GET …/without-head`, the unit list and one unit need `people.employee.read` company-wide, so nobody with a
      narrower grant sees a head through them. `without-head` carries no person at all.

## Decisions
- D1 No second check added in `heads::set`: it would repeat `Caller::require`.
- D2 Contract unchanged (its 403 is already the standard error), so no client regeneration and no hot-spot lock.
- D3 "Nobody names himself without the company-wide right" follows from the rule. With the right it is allowed and audited.
  A head still never decides his own request (T-0171).

## Seen, not changed
- A company-wide role with the write code but not the read code gets the changed unit back in the answer, with the name of
  its head. The editor shows read as needed for write. Only a hand-made role does this, and only for a unit he may change.

## Evidence (filled by owner before moving to review/)
- The tests do NOT fail on the code before this card, because the fault was not there. They fail when somebody replaces
  `require` with a check that accepts any grant (by reading; this was not run).
- Local: `cargo fmt --all --check` clean. Nothing compiled locally (low memory); CI compiles and runs the DB tests.
- CI: run 49652548064 at 0095f82c, ci-gate green. `department_head_db` 7 passed, 0 ignored, with
  `only_a_company_wide_grant_changes_units_and_their_heads`; `org_units_and_positions_need_a_company_wide_grant` passed.

## Log
- 2026-12-16 claude-backend: card created, code read, finding not confirmed, tests and docs written.
- 2026-12-16 claude-qa: APPROVE (fast lane, one round). Claim confirmed by reading `access`: `require` checks `Target::Tenant`,
  which only `DataScope::All` covers (`scope_covers`); heads::set, without_head (via list) and all org-unit reads/writes
  call it. Both tests green in CI run 49655935406. Production change = one doc comment. Merged to main by claude-qa.
