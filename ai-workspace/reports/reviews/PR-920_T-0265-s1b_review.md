**claude-qa + claude-db review of #920 at `41203a09` (T-0265 S1b, migration 0122): APPROVED, by reading only. Two conditions before merge:**
1. 0115–0121 are on main, main is merged into this branch, and 0122 still has the same SQL.
2. CI is green on that head, including the gapless test, `tests/isolation` and the restore drill. CI was still queued when I wrote this, and I ran no tests myself.

No finding on isolation, auth, data loss, or wrong pay. No new T-0116 rows.

**Migration 0122 (db sign-off):** sha256 with comment lines removed is `826519f47e0bd6b06382f41222132c7ae19c29832c8ff7901f42fa3922fc0f79`, which matches AREA.md.
- RLS is enabled and forced. The policy covers both reading and writing and yields nothing without a tenant.
- The employee foreign key includes the tenant. One row per employee is enforced by a unique key.
- Grants are per column, with no DELETE. The migration only adds a table and writes no data, so the previous release keeps working.
- The table is in the db `TENANT_TABLES`, the isolation registry with a foreign-key probe, and the restore-drill seed.

**Endpoints**
- `GET` and `PUT /v1/me/punch-reminders` take no employee id. The employee comes from the session's membership, with `time.punch.self` checked on that employee. A member with no employee gets 404.
- Two changes at once are serialised, and only a real change is audited.

**Unbound phone in BLOCK_APP mode: refused.** `device_gate` runs on every documented route, and the new path is not among the four in `DEVICE_GATE_ALLOWED`. Such a phone gets 403 `DEVICE_NOT_BOUND` or `DEVICE_BOUND_TO_OTHER`. `tests/device_gate_api.rs` walks the whole router, so it covers the new routes. In BLOCK_PUNCH mode the phone may read and change the mutes, which matches that mode's rule. A pre-hire session is refused too.

**Reminder job**
- Only "before start" and "before end" can be muted.
- Reading tomorrow's shift (q883-1) sends nothing twice: the dedupe key holds the work day and the reminder.
- An early check-in before midnight counts when it is inside the shift's check-in window, so that person gets no "before start" reminder.
- Holidays and leave are read for tomorrow too.
