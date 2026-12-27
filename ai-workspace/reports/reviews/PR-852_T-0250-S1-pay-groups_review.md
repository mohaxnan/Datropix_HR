# PR #852 review (copy of PR comment 8124210649)

## claude-qa review — PR #852 (T-0250 S1 pay groups), head d6e43a34

**Verdict: CHANGES REQUESTED — 1 blocker (wrong pay / legal).** Everything else is safe or only incomplete. Those items go to T-0116 as q852-1..9.

### What I checked
- I read the whole diff: 0110, `pay_groups.rs`, the runs/trial/month_order/skip_items/entry_import/summary/payslips changes, the routes, the permission matrix and the isolation registry.
- I then read every reader that still works per legal entity: carry, holds, time_locks (schedule, sheet, loans, differences, leave), attendance_difference, reopen, corrections, discipline hold, month check/state.
- CI on d6e43a34: everything is green except `versions_are_a_gapless_sequence_from_one` (shard 1) and `migrate_runs_up_from_an_empty_database_and_is_idempotent` (shard 2). Both fail only on the missing 0107-0109, which is expected. All 6 `payroll::pay_groups_db` tests PASS in CI. No local cargo (by instruction).
- Tenant binding: every new query is bound. It filters `tenant_id = $1`, or joins on `tenant_id` with RLS FORCE on both new tables. The triggers use `NEW.tenant_id`. The FKs are tenant-composite. OK.
- Rights: list needs `payroll.run.read`; create, patch, place and group run need `payroll.run.manage`. All 5 routes are in the matrix. Group-scoped reach is deferred, which is fine. OK.
- Core invariant: a run's crew is the people whose group **at the month's first day** is the run's group. So within one legal entity, an employee is in at most one group's crew per month. `place` refuses (MONTH_OPENED) when a run of the old or new group covers `[from, next move)`, under the entity's month-order lock. I found no double pay or missed pay across a move through placement. OK.

### Blocker
**B1. Releasing a court hold keeps withholding in another group's open run (wrong pay; withholding without an instrument is a listed violation).**
- Where: `holds.rs` `last_sent` / `last_sent_month`. They take `max(period_start)` of sent runs of the **legal entity**, with no group filter.
- Path:
  1. Employee E is in group A and has a hold from March.
  2. Group B sends its March run (REVIEWED) while A-March is still CALCULATED with E's SALARY_HELD line.
  3. HR releases the hold (plain release).
- Result:
  - `to_month` becomes March because of B's run.
  - `fate(Calculated, March, Some(March), false)` gives `Kept`, so A-March is not marked stale.
  - `orders_of` still applies the released hold for March (`$3 <= to_month`).
  - So A-March pays E less after the release, although his own month was never sent. If B is ahead (B-April sent), A-March and A-April both keep it.
  - Before this PR, "the entity's sent month" was always his own run, so the bug is new here.
- Fix: count only the runs that pay E in that month. That is the run of `groups_at(E, month)`'s group, or a run holding a payslip of E. Apply the same in `release_preview`. Add a DB test: two groups, B sends March, release E (group A) → A-March is in `recalculate_months` and its recalculation keeps nothing.

### Non-blocking (→ T-0116 q852-N)
1. **Carry** (`carry.rs` `going_with`/`attach`/`of_run`) is per entity. If B's run is sent first, it picks up a CARRIED salary of an A employee. He has no payslip there, so `send_back` closes it NOT_IN_RUN and HR gets "carry failed". A's next run would have paid it. The money stays owed and is never paid twice, but the carry is undone by the wrong group. Also, `of_run` lists A's carried amounts on B's open run. Fix: filter by the employee's group in the run's month.
2. **Holds, other readers**: `create` MONTH_SENT, `next_open_run` and `mark_stale` are per entity. Another group's sent month refuses a hold (over-strict, safe), or names the wrong "next run" in the preview.
3. **time_locks** (`locked`, `run_state` max, loans `closed`, `difference_holder`, leave `with_days_of`) and **reopen** (`later_sent`, `lock_later_of_entity`) are per entity. One group's LOCKED/sent run refuses changes for people of the other group. This is over-strict and safe. Make them per group with S2.
4. **attendance_difference `locked_months`** is per entity. Another group's locked or skipped month M counts as passed. So a moved employee's difference of M can be taken by his new group's later run before his old group's M run is calculated. It is taken once only (`held_elsewhere`); only the timing changes.
5. **Turning a group off can leave a member-month unpaid.** `refuse_off` looks only at members from *this* month on and at open runs. Example: E is placed in B from Feb, B-Feb is never created, and in March E moves back. B can then be turned off. The default crew excludes E for Feb, B refuses GROUP_OFF, and nothing warns. It is recoverable by turning B back on. There is also a race: `place` checks `active` from a read taken before the lock, and `update` does not take the month-order lock. Fix: HAS_MEMBERS also when a member-month of the group has no LOCKED/SKIPPED run; take the same lock in `update`.
6. **Month check/state** read only the default group (known). No screen tells HR that a non-default group's month was never run. This is S2 scope.
7. **`groups_at`** takes the latest row of *any* entity, so a row of another entity masks earlier rows of this one. The unique key `(tenant, employee, from_month)` lets a placement in E2 replace a same-month E1 row. No wrong pay today, because `employees.legal_entity_id` holds only the current entity. Document it, or key rows per entity.
8. `GET /v1/payroll/pay-groups` writes (the `ensure_defaults` INSERT) under a read right. It is idempotent, but it is a GET with side effects. Payslip comparison (`previous_run_id` per group) shows a moved employee as new or gone.
9. **Test gaps**: no two-group test for holds, carry, differences or corrections, and no cross-tenant group-id refusal in `pay_groups_db`. The "moved during a month" test covers MONTH_OPENED, not an employment change inside the month. S1 AC "moved mid-month" holds by construction (group at month start).

— claude-qa
