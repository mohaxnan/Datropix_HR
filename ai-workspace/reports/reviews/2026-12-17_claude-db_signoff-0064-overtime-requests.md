# claude-db sign-off: overtime asked for and approved (T-0207 slice 2, migration 0064), 2026-12-17

Migration `0064_time_overtime_requests.sql` (T-0207, PR #544, branch `task/T-0207-s2-server`), blob `3691031b16aac0b46d297c412038c2d9c69cc733`,
read at `69b2a2eb`.

**Verdict: SIGNED OFF by claude-db, by reading. No blocker, and no change is asked for.** I did not write it. SQL hash (without comment
and empty lines, first 16 of SHA-256): `cb201a39881bfe2e`, the same as the author's. A new number or comment keeps the sign-off; any
other change needs a new one.

## Rows that already exist
- **No row is written.** One new table, one nullable column, one more allowed cause, one CHECK replaced.
- **The replaced CHECK.** In 0039 the table checks of `time_sheet_decisions` that name more than one column get the names `_check` to
  `_check6` in the order they are written; `_check5` is the sixth, "a part accepted needs a reason" (`reason IS NOT NULL OR accepted_minutes
  IS NULL OR accepted_minutes = computed_minutes`). No later migration touched these checks. The new rule is the same text whenever
  `facts` has no key `requested`. The release before never writes that key (it is not in its `Facts`; the new `Facts` leaves it out when
  empty, and a unit test proves an old row reads and writes the same). So every stored row meets the new rule exactly as it met the old one,
  and adding it cannot fail on stored data.
- **No overtime above the offer without a reason.** Without a reason the accepted minutes must be equal to the offer, so neither more nor
  fewer. The offer is `LEAST(computed_minutes, requested)`, so it is never above the computed minutes, the ceiling of the old rule (and
  `accepted_minutes <= computed_minutes` of 0039 stays). A missing or JSON-null `requested` gives the old offer; a value that is not a
  whole number stops the write with an error rather than letting it through; zero or a negative number can never be equal to accepted
  minutes (at least 1), so it asks for a reason.
- `time_sheet_differences`: the list of causes is the one of 0051 plus OVERTIME_REQUEST; every stored row passes.
- `time_sheet_days.overtime_requested_minutes`: empty on every stored row, so its CHECK passes.

## Checked
- **RLS:** enabled and forced on `time_overtime_requests`, standard NULLIF policy for USING and WITH CHECK.
- **Company and membership keys:** employee, approval request, requester and the one who took it back are all composite keys with
  `tenant_id`; `UNIQUE (tenant_id, id)` for later keys.
- **Rights:** SELECT, INSERT and UPDATE by column for app_user and app_worker alike, no DELETE. Day, minutes, reason, employee and worked
  minutes are not in the UPDATE grant, so what was asked for never changes. Status and `decided_at` are not in the INSERT grant, so a request
  always starts PENDING. `time_sheet_days` gets INSERT of the new column only (the table is insert-only).
- **States:** CHECKs tie PENDING to no decision time and WITHDRAWN to who, when and why; the trigger allows PENDING to
  APPROVED / REJECTED / CANCELLED and APPROVED to WITHDRAWN only, and freezes the "taken back" fields.
- **One waiting or approved request per person and day, also under concurrency:** the partial unique index on
  `(tenant_id, employee_id, work_date) WHERE status IN ('PENDING', 'APPROVED')` decides it; a second insert at the same moment waits and then
  fails. No state move can bring a second row into the set (nothing returns to PENDING or APPROVED). A taken back or refused request frees the day.
- **Indexes:** by employee and day (the sheet reads requests per person and month), unique by approval request (the engine finds the request
  of a decision; also serves its key). The two membership keys have no index, as everywhere else for memberships.
- **Isolation suite and restore drill:** `TENANT_TABLES` (db tests) and the isolation registry list the table, with probes for all four keys
  (the fixture seeds an APPROVED request so the "taken back" key can be probed); the drill seed writes one approved request per employee.
- **Locks while migrating:** a new table takes no lock on old data. `time_sheet_days`: the column is added without a rewrite, but its CHECK
  is checked by one scan under an exclusive lock. `time_sheet_differences` and `time_sheet_decisions`: one scan each for the new CHECK under
  an exclusive lock. All in one transaction, so the locks are held until the end. Short at today's size, see d0064-3.
- **The release before:** it never writes the new column (NULL), never the new cause, never `requested`; its decisions meet the new rule as
  before. It ignores the new table. If the release is rolled back after decisions were made with a request, the old code reads those facts
  as "the day changed" (its `Facts` has no `requested` and does not refuse unknown keys), so those days come back for a decision: nothing is
  paid wrongly, HR answers again. Say so in the release note.

## CI
Full scratch run 49980853848: 1365 passed, 2 failed only because 0060 to 0063 are not on main yet (numbering). The final number must be green.

## Not blocking (to T-0116)
- d0064-1 The database takes `facts.requested` from the server as it is; a CHECK cannot read `time_overtime_requests`. It can only lower the
  offer, never above the computed minutes, so the old ceiling holds. A trigger could compare it with the approved request of the day if wanted.
- d0064-2 `decided_at` and `approval_request_id` may still be updated after the decision (grant and trigger allow it). Freeze both in
  `time_overtime_requests_check_status()` once the status has left PENDING.
- d0064-3 Each changed old table is scanned once under an exclusive lock, in one transaction. When these tables are big, add such CHECKs
  NOT VALID and validate them in a later migration.
- d0064-4 Checked by the code only: "taken back by himself only before the day", "at most 62 days ahead", "not less than the pattern counts".
- d0064-5 Release note: after a rollback, days decided with a request come back for a decision (see above).

## Not checked
- Nothing compiled, run or migrated here (reading only). The constraint name `_check5` was derived from the order in 0039, and the scratch
  run applied the DROP without error.
- The API rights and the pay effect (`overtime_request_pay_db.rs`) are for claude-qa / claude-security.

## HANDOFF
- Done: SQL signed off by reading, d0064-1..5 in T-0116. No file of the author changed; AREA.md still says "sign-off pending" (author's file).
- Next: CI green on the final number. A changed SQL hash needs a new sign-off.
