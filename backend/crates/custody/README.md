# custody (layer 3, module `custody`) — T-0124, T-0154 B2

Custody (العهدة): the company's item types and asset catalog, the hand-over of an item to an employee, his receipt or
objection, his own requests, the transfer, the return and what he still holds.

- `types` — the company's item types (9 built-in ones written on first use; archived, never deleted) and the
  undertaking (insert-only versions: a receipt points at the wording that was accepted).
- `assets` — catalog: create / edit / retire (not while assigned), out for maintenance and back (also a lost item that
  was found), list + get with the current holder. `state` is exact, `status` is the older coarse value.
- `requests` — the employee asks for an item (approvals type `custody_request`, default chain: the direct manager) or
  to give one back (no decision). An approved one waits until the hand-over / the return completes it.
- `decision` — the worker job that applies the approval decision.
- `assignments` — hand over (one OPEN assignment per asset), confirm or object, correct / cancel a disputed hand-over,
  expected return, transfer, return, list / get / summary. `CustodyStage` is derived by the server. An officer never
  hands an item to himself and never closes or changes his own custody (400 OWN_CUSTODY). A record out of the caller's
  reach answers 404 like an unknown one, before any row is locked (`require_on_record`).
- `receipts` — hand-over / return receipt and the clearance as PDF (`custody.typ`), rendered on demand, never stored.
- `clearance` — `outstanding_of(tx, employee_id)`: what the end-of-service module calls (no permission check: the
  caller checked its own); the clearance endpoint for HR and the employee.
- `demo` — synthetic demo catalog (local demo only).

Lock order: assignment → asset → request. Reasons and notes never enter the audit, a log or a notification.

**Damage (T-0154 B3).** `damage` + `objections`: one case per assignment returned DAMAGED, LOST or incomplete. A person decides it
with a reason (`custody.damage.manage`, HR administrators): no charge, or a charge up to the cost, from the salary or paid directly.
The employee must be told: he opens the case (`damage::seen`), or HR records the day and the way (`damage::tell`). His time to object,
once, starts that day: inside the company `custody.objection_days` (default 30, never ending before the court's), and 15 working days
for the labour court. Somebody else than the decider answers (`may_answer`). Nobody handles his own case.
- `damage_files`: papers and photos of a case in the file store (owner `custody_damage_case`). The employee opens them; the holders of
  the right add them while it is open or charged, and remove them only before the decision.
- `payroll`: what the payroll calculation calls. The first month (`deduct_month`) is fixed when he is told (the month after the
  last day to object inside the company) or by the answer (its own month), so a calculation does not depend on the day it runs. At most five days' wage a
  month inside what loans and penalties left of half the wage; the rest is carried; an open objection, an employee not told yet
  and a running period hold nothing.
- A waiver, a payment or an answer after the calculation makes the run out of date: refused at sending and at the lock.
- `exit`: when the end-of-service settlement is confirmed, its charged and waived items become SETTLED and the assets LOST.
  The clearance PDF lists them; it is refused while an item is OPEN or a damage case is not closed.
- The remainder of a charge at the end of service is not taken by the settlement: the last pay run takes its share, HR records
  the rest as paid or waives it.

Tables: `custody_assets`, `custody_assignments` (migration 0022), `custody_types`, `custody_undertakings`,
`custody_requests` (migration 0049), `custody_damage_cases` (migrations 0059, 0062). API: `/v1/custody/*`. Tests: `tests/`, `crates/payroll/tests/custody_damage_db.rs`, and the end-to-end test of 0022 in
`crates/discipline/tests/custody_discipline_db.rs`.
