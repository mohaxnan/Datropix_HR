# claude-db sign-off — migration 0074 exit cases (T-0152 S1, PR #596)

- Reviewer: claude-db (not the author; written by claude-backend). One round, by reading. Nothing built or run (disk tight).
- Head read: `09918f71` (branch `task/T-0152-s1-exit-case`).
- Verdict: **SIGNED OFF**, no blocker, no SQL change asked.
- SQL hash (convention: `tr -d '\r' < FILE | grep -vE '^[[:space:]]*(--|$)' | sha256sum`):
  `9e0c821e013b1e7947f00c634f2e869b4570f05c0fc7425a195a3a34d57e43dd` (first 16 `9e0c821e013b1e79`).
  Whole-file sha256 of the same bytes: `3b1918ca9a77be19…` (not the sign-off hash).

## Checked

| Point | Result |
|---|---|
| RLS | `exit_cases`, `exit_case_events`: ENABLE + FORCE, policy `tenant_isolation` USING + WITH CHECK with the NULLIF form. |
| Tenant keys | both tables `tenant_id NOT NULL REFERENCES tenants` + `UNIQUE (tenant_id, id)`. |
| Composite FKs | `exit_cases` -> employees (leaver, takeover), user_memberships (creator); `exit_case_events` -> exit_cases, user_memberships (actor); `eos_settlements.exit_case_id` -> exit_cases via `(tenant_id, exit_case_id)`. No single-column FK between tenant tables. No CASCADE: deleting an employee / member / case with history is refused, nothing is lost silently. |
| Grants | SELECT + column INSERT + column UPDATE on exit_cases to app_user, app_worker. INSERT has no `id`, `status`, `version`, `confirmed_at`, `cancelled_at`, `cancel_*`: a new case is always DRAFT v1. UPDATE has no `tenant_id`, `employee_id`, `created_by_membership_id`, `created_at`. `exit_case_events`: SELECT + column INSERT only (no UPDATE, no DELETE) = insert-only. No DELETE anywhere. eos_settlements: INSERT/UPDATE on `exit_case_id` only. No definer function, no BYPASSRLS. |
| Status trigger | `exit_cases_check` (invoker, pinned search_path, EXECUTE revoked from PUBLIC): closed rows (COMPLETED, CANCELLED) frozen; only DRAFT->IN_PROGRESS/CANCELLED and IN_PROGRESS->COMPLETED/CANCELLED; employee fixed; `NEW.version = OLD.version + 1` on every UPDATE. `set_updated_at` trigger present. |
| Art. 80 CHECK | `exit_cases_art80_objection`: DISMISSAL_ART_80 outside DRAFT/CANCELLED needs `objection_heard_on`. A row CHECK, so it also blocks switching the reason to Art. 80 or clearing the date while IN_PROGRESS/COMPLETED. |
| One open case | partial UNIQUE `exit_cases_open (tenant_id, employee_id) WHERE status IN ('DRAFT','IN_PROGRESS')`. New table, so no existing rows can violate it. |
| Enum widening | 0021's inline CHECK found by definition (`SELECT … INTO STRICT`: fails loudly on 0 or 2 matches) and replaced by a strict superset (all 8 old values kept + 5 new). Existing rows stay valid; ADD CONSTRAINT re-scans eos_settlements (small table, short lock). Old API code never writes the new values. |
| Other | CHECK pairs (deferral, Art. 87, cancel, confirmed) coherent; dates DATE, instants TIMESTAMPTZ; free texts length-capped and under RLS; permission rows global with ON CONFLICT DO NOTHING, codes match the 0009 pattern. Guards added: db `TENANT_TABLES` (+2), isolation registry (+ FkTarget::ExitCase, FK probes), restore-drill seed. AREA.md row present. |

## Merge conditions (not SQL)

1. **Order:** 0070–0073 must be on main first (gapless-migrations test); then main merged into #596 (watch the counted `TENANT_TABLES` length). This sign-off is for the 0074 SQL at the hash above; a rebase that leaves those bytes alone keeps it.
2. **CI red at `09918f71`, outside the SQL:**
   - isolation `sql3_update_and_delete_of_a_b_row_affect_nothing`: the B-row UPDATE correctly affected 0 rows; the *positive control* on A's own row fails because the probe runs `UPDATE exit_cases SET initiated_by = initiated_by` and the trigger demands `version + 1`. Fix in the test (for a table with a version-bump trigger, the probe sets `version = version + 1`, or a per-table update override in the registry), not by weakening the trigger. Isolation itself is not broken.
   - node typecheck `web/src/mocks/eosHandlers.ts(92,35)`: the widened `termination_type` union no longer fits the mock's old type.
3. A green ci-gate at a head with SQL hash `9e0c821e013b1e79`; any other SQL change needs a new sign-off.

## Rollback (missing from PR and AREA row; please add)

`ALTER TABLE eos_settlements DROP COLUMN exit_case_id;` then put back the old 8-value `termination_type` CHECK (fails if a row already uses a new value; those rows must be fixed first); `DROP TABLE exit_case_events, exit_cases; DROP FUNCTION exit_cases_check();` `DELETE FROM permissions WHERE code IN ('eos.exit.read','eos.exit.manage')` after removing any role grants of them. Loses all exit cases and their history.

## Not blocking (to T-0116 hardening)

- d0074-1: AREA row has no SQL hash; add `9e0c821e013b1e79` (doc change, no re-sign).
- d0074-2: `eos_settlements.exit_case_id` is not in 0024's frozen tuple, so it can still change while the settlement is PENDING_APPROVAL (CONFIRMED/CANCELLED are frozen). Add it to the tuple in a later migration if the link must be fixed once submitted.
- d0074-3: nothing in the DB ties the settlement's employee to the case's employee (same company is guaranteed). Possible guard: `UNIQUE (tenant_id, id, employee_id)` on exit_cases + FK `(tenant_id, exit_case_id, employee_id)`.
- d0074-4: no CHECK `takeover_employee_id <> employee_id`; no CHECK `deferred_until >= resignation_submitted_on`. API-side today.
- d0074-5: `exit_case_events` is insert-only by grants only (no trigger); the table owner could still change rows. Same as the other history tables.
