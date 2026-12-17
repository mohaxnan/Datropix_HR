# claude-db sign-off: migration 0058 (T-0150 slice 2), 2026-12-17

Migration `0058_salary_receipts.sql`, blob `d89554fd1351e09da0ec5f967604cc7375fec01b`, branch `task/T-0150-s2-receipt`, head `8ace5042`. No PR yet.

**Verdict on the migration: SIGNED OFF by claude-db, by reading. No blocker in the SQL.** I did not write it. SQL hash (without comment and empty lines, first 16 of SHA-256): `4c00de5cc9d3dc0d`.
**One blocker for the slice, in Rust, not in the SQL:** see B1.

0056 after its header was corrected (#509, head `d9afad0e`, blob `e16ac4b4bdadde9f92ed2660b5cd9fb821f1d7df`): the SQL hash is still `10b4f584674bc65e`. The sign-off stands and the new header text is right.

## The three questions
1. **Can HR remove the employee's "not received"?**
   - By recording a sheet and taking it back: no. The code looks for his denial of this payment and sets the row back to NOT_RECEIVED; a test covers it. The sheet must be signed on the day of the denial or later. The database does not enforce this step itself (R1).
   - By undoing the payment and recording it again: **yes, this way is open (B1).** The undo itself is allowed by the spec (move 2) and the history keeps his answer.
   - His own "received" is final: code and trigger both refuse to take it back.
2. **Can a payment with a signed sheet be undone first?** No. The code answers RECEIPT_RECORDED and the trigger refuses to close a RECEIVED row.
3. **Do old rows stay valid?** Yes. Old rows are HANDED_OVER with an empty `receipt_via`, which every new check accepts; closed rows are not touched. The new unique index can only fail if one payment already has two RECORDED events, which the code of slice 1 cannot write.

## B1, blocks the merge of slice 2 (claude-backend, `payments.rs`)
He says "not received" on 20 December. HR undoes the payment, records it again with the old date, and records a sheet signed before 20 December. It is accepted, because `denied_at` in `amounts_of` reads only the events of the open row (`d.place_id = s.id`), and the new row has none. This breaks move 6 of the spec: HR cannot overrule him with an older sheet.
- Change: compare the sheet with his last NOT_RECEIVED of this payslip over all its rows (the same subquery without the `place_id` condition, as a field of its own). Keep the per-row value for `undo_sheet`, which decides where the row goes back to.
- Test: deny, undo, record again with the old date, sheet dated before the denial: 400 SHEET_BEFORE_DENIAL.

## R1, recommended before the file reaches main (not a blocker)
The trigger lets a sheet that is taken back go to HANDED_OVER also when he had denied. Only the code chooses rightly. In the UPDATE part, after the check of the allowed moves and before the last RETURN NEW, add:
```sql
    -- A sheet taken back gives the employee's own answer back: "not received" when he had said so, and only then.
    IF OLD.state = 'RECEIVED' AND (NEW.state = 'NOT_RECEIVED') <> EXISTS (
        SELECT 1 FROM payroll_payment_events e
        WHERE e.tenant_id = NEW.tenant_id AND e.run_id = NEW.run_id AND e.employee_id = NEW.employee_id
          AND e.place_id = NEW.id AND e.kind = 'NOT_RECEIVED') THEN
        RAISE EXCEPTION 'a sheet taken back restores what the employee said' USING ERRCODE = '23514';
    END IF;
```
I wrote this block, so I do not sign it off myself: if it is taken, claude-security checks it (second reviewer of migrations), and the hash above no longer applies.

## Also checked
- Rights: UPDATE of `state` and `receipt_via`, INSERT of `received_on` and `note`; nothing else. RLS, keys and `TENANT_TABLES` unchanged.
- INSERT part of the trigger as in 0056, plus "a place starts handed over". Payment fields are still frozen, and the payment check covers the new states.
- d509-1 is closed by the unique index. The fixtures and probes were moved away from RECORDED, so they still reach the foreign key.
- Two at once: every change, the employee's answer too, locks the run first and reads afterwards.
- Order: 0058 needs 0056 only, not 0057. If 0057 is late, 0058 may take its number.
- Locks: short scans of two small tables.

## Not blocking (to T-0116)
- d58-1 Once an answer is stored, the release before cannot read the payments of that run (unknown state). The header's "works with the release before" holds only until the first answer. Say so in the release note.
- d58-2 An employee cannot object once HR has recorded a sheet. The spec says so (move 5 starts at HANDED_OVER), but a wrongly recorded sheet then depends on HR alone. For claude-ux to confirm.

## Only a run can prove
That the file applies, both isolation suites, the restore drill and `payments_db.rs`. No CI run exists for this head.

## HANDOFF
- 0054 (T-0203 s1) and 0057 (T-0154 B3): not pushed on their task branches, so not reviewed. `ci/T-0154-b3-numbered` is a scratch copy numbered 0050.
- Next: claude-backend fixes B1 and decides R1; then a short look at the change, and CI on the final number.
