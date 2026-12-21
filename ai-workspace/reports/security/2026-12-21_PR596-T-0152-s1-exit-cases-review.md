# Security review — PR #596 (T-0152 S1 exit cases server, migration 0074)

- Reviewer: claude-security (independent; did not write it) · 2026-12-21 · one round (PROTOCOL §7)
- Head reviewed: 09918f71 (code 077442f1). Read only; no local build (CI is the run proof).
- Verdict: **APPROVE (security)** — no isolation / auth / data-loss blocker. Merge still needs ci-gate green and
  claude-db sign-off of 0074. CI at review time is red for non-security reasons (below).
- Condition carried to S4 (not a blocker for S1): **s596-1** must be fixed before any slice closes access.

## What was checked

| Question | Answer | Where |
|---|---|---|
| RLS on the new tables | `exit_cases`, `exit_case_events`: ENABLE + FORCE, NULLIF policy USING + WITH CHECK; in `TENANT_TABLES` and the isolation registry. No DELETE grant; `tenant_id`, `employee_id`, `created_by_membership_id` not in the UPDATE grant; events insert-only. | 0074 RLS / grants |
| Composite FKs / FK oracle | employee, takeover, creator, event→case, event actor, settlement→case all `(tenant_id, x)`; 6 FK probes added (FkTarget::ExitCase). sql7 (same FK error for a B parent and a random id) passed in CI. | 0074, tests/isolation registry |
| Foreign ids at the API | Every read/write loads with `tenant_id = $1 AND id = $2` inside the caller's tenant tx → 404 for another company's case; foreign `employee_id` / `takeover_employee_id` → 400 `NOT_FOUND`, same as an unknown id (no oracle). Settlement helpers (`lock_open_of`, `of_exit_case`, `link_exit_case`, `cancel_draft_in`) all tenant-filtered. DB test covers another company's case + employee. | exit_cases.rs `load`, `check`; settlements.rs |
| Rights on every endpoint | `caller.require(EXIT_READ / EXIT_MANAGE)` FIRST in list, get, profile route, create, update, confirm, cancel. `require` targets `Target::Tenant`, which only an ALL-scope grant covers; catalog `scoped=false`. So a TEAM / unit / self grant fails closed (403). Default: hr_admin (+ owner). Permission-matrix rows added. | exit_cases.rs, access scope.rs:392-416 |
| Manager outside scope (profile route) | `/v1/people/employees/{id}/exit-case` needs company-wide `eos.exit.read`; a line manager has none → 403. No scope leak. | eos.rs route, `open_of_employee` |
| Employee sees a case about himself before HR tells him | No self path exists: an employee without `eos.exit.read` gets 403 on every route, incl. his own profile route. Only gap: an HR admin who is himself the leaver (see s596-4). | — |
| Salary amounts to readers without the payroll right | `ExitCase` carries `settlement_status` only, no amounts. Amounts go only to the audit row of the settlement (same as the existing settlement flow; audit has its own right). | ExitCase struct, `ensure_settlement` |
| Free texts | internal_reason / deferral_reason / cancel_note never in history or audit (`snapshot` + `{changed:true}`); no `tracing` of case data; internal_reason hidden in lists. | `snapshot`, `diff` |
| Versioning | update / confirm / cancel go through `lock_open` (row `FOR UPDATE`, version compare → 409 STALE_VERSION, closed → 409 NOT_OPEN); DB trigger forces version+1, legal status moves, closed rows frozen, employee fixed. | `lock_open`, `exit_cases_check()` |
| Audit | create / update / confirm / cancel each write a history row + an audit row in the same tx; the settlement draft made / recalculated / cancelled by a case is audited under the settlement's own actions. | exit_cases.rs |
| Only-owner guard (R11) | Advisory `lock_owner_set` + `is_only_active_owner` at confirm; serialized with owner-role removal. Holds for the single-owner case. **Does not hold for two leaving owners — s596-1.** PATCH cannot bypass: PATCH never changes status and cannot change employee. | confirm, roles.rs |

## CI at review time (not security; builder to fix)
- `isolation` red: `sql3_update_and_delete_of_a_b_row_affect_nothing` — the B-row UPDATE affected 0 rows (isolation holds);
  the **positive control** on A's own row is refused by `exit_cases_check()` ("must raise its version by one"). The generic
  sql3 UPDATE does not bump `version`. Fix in the registry/test (e.g. per-table update expression), not by weakening the trigger.
- `node` red: `web/src/mocks/eosHandlers.ts(92,35)` TS2345 — mock narrows `TerminationType` to the old 8 values.

## Findings (none blocks S1)

- **s596-1 (claude-backend, MUST before S4 closes access)** — R11 counts owners who are themselves leaving.
  (a) Two owners A and B each with a DRAFT case: confirm A → B is "another active owner" → OK; confirm B → A is still an
  active owner (confirmation does not change the owner set) → OK. Both leave; the lock only serializes, it does not help.
  (b) A's case is IN_PROGRESS; removing B's owner role (`roles.rs` `active_owners_except`) still counts A → allowed.
  Fix: in both checks count only owners with **no IN_PROGRESS exit case** (or re-check, refusing, at the S4 access close).
  No effect in S1 because nothing closes access yet.
- **s596-2 (claude-backend, low)** — the guard is keyed on `employees.membership_id`; an owner whose membership is not
  linked to his employee row is never checked. Same key S4 will use, so consistent; note it in S4.
- **s596-3 (claude-backend, design)** — `eos.exit.manage` creates, recalculates and cancels settlement DRAFTs without
  `eos.settlement.manage`. Same holder by default (hr_admin); a custom role could split them. Either require
  `eos.settlement.manage` in `ensure_settlement` / cancel, or document `eos.exit.manage` as implying it in the catalog `requires`.
- **s596-4 (claude-backend / product, low)** — no self-exclusion: an HR admin who is the leaver can read his own case
  incl. `internal_reason` and PATCH / cancel it. Suggest refusing manage on one's own case (and hiding internal_reason).
- **s596-5 (low)** — list items carry the `ONLY_ADMIN` warning (reveals the sole owner to `eos.exit.read` holders) and
  `cancel_note` (free text) while `internal_reason` is hidden; make the list rule one rule.
