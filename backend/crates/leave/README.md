# leave (layer 3) — T-0118

Leave types per Saudi labour law **as data**, public holidays, balances with accrual from the hire date, and leave
requests that run through the `approvals` engine. Migration `0017_leave.sql`.

| Module | What |
|--------|------|
| `law` | the Saudi defaults (annual 21 → 30 after 5 years, sick 30/60/30 tiers, marriage 5, bereavement 5, paternity 3, hajj 10–15 once after 2 years, exam, unpaid; holidays 2025–2027) and the pure arithmetic (accrual, working days, sick tiers, the sick days of a payroll month per tier) — unit-tested |
| `types` | the company's leave types; a law change = a new version row (`effective_from`) |
| `holidays` | public holidays (seeded; add / delete) |
| `balances` | accrued / adjustments / used / pending / available, hundredths of a day; opening-balance adjustments |
| `requests` | submit (leave row + approvals request in ONE transaction), get, list, day count, `me` |
| `decision` | worker job `leave.request.decided`, subscribed to `request.approved/rejected/cancelled`: status + `used` (idempotent) |
| `cancel` | HR takes back an approved leave: preview and cancel, with a reason (T-0221) |
| `demo` | synthetic demo data (bin `demo-seed-leave`, local only) |

- First use seeds the company's data (`ensure_setup`): 8 types, the holidays, the approvals type `leave` with the
  default chain direct manager (3 days, escalate) → `hr_admin`.
- People data only through `people::directory` (facts, scope subject, user link). The approvals engine gets the
  `PeopleDirectory` (subject = employee; manager chain = managers' users).
- Carry-over cap (T-0118b) = company setting `leave.annual_carry_over_max_days` (default 30, 0–366): at the end of
  every completed SERVICE year (hire date + k years) annual days held above the cap are forfeited
  (`forfeited_x100` on the balance). Approved requests count in the service year they start in.
- Taking back (T-0221, `leave.type.manage`, never one's own): APPROVED → CANCELLED with who, when and why (migration 0048);
  `used_x100` gets its days back, all else is computed from APPROVED requests. Refused when a day is in a LOCKED pay run:
  the port `cancel::PayRuns`, implemented by payroll; a composition root that forgets it gets an error, never a cancel.
- Weekend = company setting `work.weekend_days` (tenancy); WORKING types skip weekend days and holidays.
- Permissions: `leave.request.read` (everyone, scoped on the employee), `leave.request.submit` (everyone, self),
  `leave.request.submit_on_behalf` (HR), `leave.type.manage` (hr_admin), `leave.paper.open` (HR; the paper of a request, T-0208). Approvals permissions apply as well.
- Tests: `cargo test -p leave` (unit + `tests/leave_db.rs` on a real PostgreSQL).
