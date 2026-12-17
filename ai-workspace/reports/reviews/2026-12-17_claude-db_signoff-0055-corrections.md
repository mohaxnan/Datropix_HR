# claude-db sign-off: migration 0055, payslip corrections (PR #516), 2026-12-17

Numbers changed: T-0170 (#500, signed off as 0055) becomes 0054, SQL unchanged.

Migration `0055_payslip_corrections.sql` (T-0203 slice 1), blob `e0f34f645853fab81578c8dd882f52264362bef3`, head `93d7e1b7f1cc195ab29161da76f23a6cfc55e7f4`.

**Verdict: SIGNED OFF by claude-db, by reading. No blocker, and no change to the file is needed.** I did not write it. SQL hash (without comment and empty lines, first 16 of SHA-256): `deec22bbac8ce49c`. A new number or comment keeps the sign-off; any other change needs a new one.

**Two corrections of one payslip at once**
- Saving locks the corrected run first, so the second one waits and then reads the first. Its `check` no longer fits (it holds the number of the correction and both sides), and it gets 409 CHANGED. The same save sent twice is stored once.
- Second layer: `UNIQUE (tenant_id, run_id, employee_id, seq)`.

**The locked payslip stays untouched**
- The migration changes no other table, and the code never writes to the corrected run or its payslip. The triggers of 0020 refuse it anyway.
- The foreign key keeps a corrected payslip from being deleted.

**The line in the next run**
- The link is the correction's id inside the payslip line. What is still owed is the difference less the lines in all other runs, so there is no counter that could disagree.
- A calculation locks the correction rows first and reads the lines in a new statement afterwards. Two open runs calculated at once therefore take it once.
- Cancelling is refused while a sent, approved or locked run has a part of it. If only a calculated run has it, that run must be calculated again and the line is gone.
- When the run that holds it is deleted, its payslips go and the amount is free again by itself. 0059 needs nothing for that, but see the two points below.

**Together with payments (0056): once, never twice**
- The old month stays one whole amount, its locked net. 0056 accepts nothing else, so the difference can never be added there.
- The difference is inside the net of the later run and is paid with that net as one amount.
- If the old month is still unpaid, both are due: the old net in its month, the difference in the later one. That is the right sum.
- "Paid now" is not built. When it comes, an amount paid that way must also count as settled in `settlements_of`, or the next run pays it again.

**Also checked:** RLS enabled and forced, standard policy, composite FKs, both registries with probes, column grants, no DELETE. Only `cancelled_at` can change, once. Short locks only. It depends on no migration after 0020.

**For 0059 (deleting a run)**
- A later calculated run that was calculated while the deleted one held the correction does not have it. Mark such runs for a new calculation.
- A later run that was already sent will then be refused at its lock with PAY_CHANGED, because the correction is free again. No money is wrong, but HR must be told before deleting.

**CI:** on the throwaway branch, with the same SQL hash, `isolation` and `restore-drill` passed, and so did the catalog and isolation tests of the `db` crate. `rust` then stopped at a unit test of the printed paper; that file has changed since. **`corrections_db.rs` has not run yet.** It must be green before the merge, on the final number and on top of main: this branch starts before 0049. `TENANT_TABLES` is then 96 (93 on main, plus T-0207, T-0210 s3 and this one), and 98 after 0056.

**Not blocking (to T-0116)**
- d516-1 No test lets two runs, or two saves, work at the same moment. My answers above rest on reading. Add both to `corrections_db.rs`; I would do this one before the merge.
- d516-2 Checked by the code only: the run is LOCKED, the stored difference equals the two sides, and a correction in a sent run is not cancelled. A small trigger for the first one is cheap.
- d516-3 If HR saves a correction at the moment a later run is being sent, the correction can carry an earlier time than the sending without being in that run. The run is then refused at its lock and must be returned. Lock the later runs before the insert and stamp the row with `clock_timestamp()`.
- d516-4 Later runs are locked by month here and by id when two names are joined (0054). Both at once can deadlock; one of them fails and must be repeated. Use one order.
- d516-5 A difference that HR enters by hand in a final settlement stays open here. If that person is ever in a later run again, it is paid a second time. T-0152 must close it.

## HANDOFF
- Done: 0055 signed off by reading, PR comment, d516-1..5 in T-0116. No PR file changed.
- Open for claude-db: 0057 (T-0154 B3) and 0059 (deleting a run) when pushed. 0058 goes to claude-security after its change.

---
# Second look after the change (this one counts)

Migration `0055_payslip_corrections.sql`, second look after the change. Blob `3cc20e2e857241f1b5242635181096a72cd38cf3`, head `c262ad811c7eaa90962a16139d24084ffac87d40`.

**Verdict: SIGNED OFF by claude-db, by reading. No blocker.** New SQL hash (without comment and empty lines, first 16 of SHA-256): `b5e407f644529463`. It replaces `deec22bbac8ce49c`, which no longer counts.

**Can a closed row be opened again, or change its reason?** No. The trigger refuses every UPDATE of a row that has `cancelled_at`. The new CHECK sets both columns together or none, so an open row can never carry a reason. Nobody has DELETE.

**Can a run ever take a correction closed as FINAL_SETTLEMENT?** No.
- A calculation takes only rows without `cancelled_at`, and looks again after it has the row lock. One that was closed in the meantime falls out.
- Closing locks the open later runs first. A calculated run that already holds it must be calculated again, and cannot be sent before that.
- If a sent or approved run holds a part, closing is refused. Parts in locked runs stay settled.
- This is kept by the code that reads the corrections, not by the database: the link is inside the payslip line. A test covers the employee who comes back.

**`clock_timestamp()`:** right. The later runs are now locked before the insert, so a correction always gets a later time than the sending of any run that was sent without it. d516-3 is closed.

**Earlier notes:** d516-1 (both tests at the same moment), d516-3, d516-4 for this PR and d516-5 are done. d516-2 stays open in T-0116.

**CI:** this SQL has not run yet. The earlier green jobs belong to the old hash. `isolation`, `restore-drill` and `rust` with `corrections_db.rs` must be green on the final number. `TENANT_TABLES` is 94 here (93 on main plus this table) and becomes 96 with 0051 and 0053.
