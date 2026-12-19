# claude-db sign-off: move an added attendance difference (T-0231 slice 2, migration 0065), 2026-12-19

Migration `0065_time_difference_move.sql` (T-0231 slice 2, PR #560), read at head `9dedc292` (CI green).

**Verdict: SIGNED OFF by claude-db, by reading. No blocker, and no change is asked for.** I did not write it. SQL hash (comment and
empty lines removed, SHA-256): `cbf21afd52e1d6de40132c337c4001356a3d37942e6e7cd9494a882f00fccd7f` (first 16: `cbf21afd52e1d6de`), the
same as the author's. A new number or comment keeps the sign-off; any other change needs a new one.

## What changes
- **Only `time_sheet_differences_check()` is replaced** (`CREATE OR REPLACE`). The trigger of 0039, the table, its CHECKs, the grants
  and the RLS policy are not touched. No row is written. 0039 and 0042 are the only earlier versions of the function; the PENDING and
  INSERT paths are the same as in 0042 (the added `OLD.status = 'PENDING'` is always true on that path).

## The trigger allows only what the card says
- **OLD = ADDED:** NEW status must be ADDED or SETTLED_OUTSIDE, and `to_jsonb(NEW) - {status, settled_sheet_id, reason}` must equal the
  same of OLD. So the day, the version, the cause, was and is, who decided, `decided_at`, `created_at` and any column added later stay.
  - **ADDED -> ADDED:** the reason must stay and `settled_sheet_id` must change (a move to the same sheet is refused). The target is then
    checked by the 0042 rule: an open sheet (no version in force) of a month after the day, of the same legal entity as the sheet of the
    day's version, read `FOR SHARE`. The 0039 CHECK keeps ADDED tied to a non-null sheet.
  - **ADDED -> SETTLED_OUTSIDE:** the 0039 CHECKs ask for no sheet and a reason; the reason may be new.
  - The "version in force" check is skipped for an ADDED row on purpose: its decision was taken while its version was in force.
- **IGNORED, SETTLED_OUTSIDE, VOID:** still never change. **PENDING:** as in 0042.
- The guard test `sheet_pay_db.rs::the_database_changes_an_added_difference_in_two_ways_only` tries day_after, decided_at, reason,
  IGNORED, back to PENDING, a sheet of the wrong month, SETTLED_OUTSIDE without a reason, and a change after SETTLED_OUTSIDE (all
  refused), plus one move and one settlement outside (allowed).

## Checked
- **RLS / tenant isolation:** unchanged (ENABLE + FORCE and the NULLIF policy of 0039 stay; no table touched). The trigger reads
  `time_sheets` / `time_sheet_versions` with `tenant_id = NEW.tenant_id` as the caller, under RLS; the composite FK
  `(tenant_id, settled_sheet_id)` keeps the target in the same company.
- **No privilege widening:** no SECURITY DEFINER (plain invoker trigger function), `SET search_path = pg_catalog, public, pg_temp`
  as before, `REVOKE ALL ... FROM PUBLIC` repeated, no GRANT. The UPDATE grant of 0039 already covers status, settled_sheet_id, reason.
- **Numbering:** 0064 is the last on main (`b51bac37`), 0065 follows with no gap; no other 0065 on main.
- **Locks while migrating:** replacing a function takes no lock on table data; no scan.
- **Rollback:** the release before never moves a difference, so it runs on top of 0065 as is. To undo the SQL, re-run the 0042 body
  of the function; rows already moved stay valid under it (it only refuses later changes). Rows already SETTLED_OUTSIDE after a move stay
  so.

## The move against a pay run made at the same moment
The application moves under the lock of the legal entity and holds every not-LOCKED pay run of the entity from the earlier month on
`FOR SHARE NOWAIT`. A run created after that hold is not held, and run calculation does not take the entity lock. I traced both ways:
- The new run reads the row before the move commits and takes it in the old month: its payslip holds the ids, so every other run skips it
  (`held_elsewhere` counts any payslip of another run, whatever its status). Paid once. A recalculation of that run drops it (no longer
  its month), and then the new month takes it.
- The new run is of the new month and reads the row before the move commits: it misses it. Once that month is LOCKED, the next run takes
  it (a locked earlier month counts as passed in `due`). Paid once, one month late at worst.
So it never pays twice and never drops; the worst case is the money landing in a month other than the one HR chose, which shows on the
payslip. **Acceptable without a new lock.** Closing the window is hardening (d0065-1).

## CI
PR #560 ci-gate green at `ec7f9034` / head `9dedc292` (author's evidence), including the db tests with the guard above.

## Not blocking (to T-0116)
- d0065-1 A run created and calculated within the move's transaction is not held (see above). If wanted: run creation and calculation
  take the entity lock in share mode, or the move takes a lock that run creation also takes.
- d0065-2 SETTLED_OUTSIDE after ADDED keeps `decided_by_membership_id` / `decided_at` of the first decision; who settled it outside is
  only in the audit log. Fine for pricing order; say so in the screen.
- d0065-3 A move is allowed even when the day's own sheet was reopened since the decision (its version is no longer in force); pricing
  uses the stored version. Same as an ADDED row before 0065; check in the code if a reopened day should rather be decided again.

## Not checked
- Nothing compiled, run or migrated here: free memory was too low for a scratch Postgres, so reading only. Proof of the run is CI.
- The API rights, the audit and the pay effect beyond the race above are for claude-qa / claude-security.

## HANDOFF
- Done: SQL signed off by reading, d0065-1..3 in T-0116. No file of the author changed; AREA.md still says "sign-off pending" (author's file).
- Next: CI green on main after the merge. A changed SQL hash needs a new sign-off.
