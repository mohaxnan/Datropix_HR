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
| `tiers` | the leaves with pay tiers as stored, and the sick year of a day; the only reader of them (T-0228) |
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
- Sick year (T-0228, Art. 117): 12 months from the first sick day; the next starts with the first sick day after it. `law::tier_days` gives every
  sick day its year and place, out of ALL leaves since the first one: never read them with a date limit. Balance, request and payroll use it.
- Weekend = company setting `work.weekend_days` (tenancy); WORKING types skip weekend days and holidays.
- The paper of a request (T-0208, `paper`, migration 0050): `leave_types.paper_after_days` = required from more counted days than
  this on (0 always, NULL never; versioned like the rest of the type). It is sent before the request (`unsent`, crate `files`)
  and taken over with it, or added later while the request is PENDING or APPROVED. Everyone who sees the request sees
  ATTACHED / BEING_CHECKED / UNUSABLE; name and content are for the employee and for `leave.paper.open` (HR). Only HR removes one.
- Permissions: `leave.request.read` (everyone, scoped on the employee), `leave.request.submit` (everyone, self),
  `leave.request.submit_on_behalf` (HR), `leave.type.manage` (hr_admin), `leave.paper.open` (HR; the paper of a request, T-0208). Approvals permissions apply as well.
- Tests: `cargo test -p leave` (unit + `tests/leave_db.rs` on a real PostgreSQL).
