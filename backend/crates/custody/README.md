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
Damage and what is charged for it: T-0154 B3.

Tables: `custody_assets`, `custody_assignments` (migration 0022), `custody_types`, `custody_undertakings`,
`custody_requests` (migration 0049). API: `/v1/custody/*`. Tests: `tests/`, and the end-to-end test of 0022 in
`crates/discipline/tests/custody_discipline_db.rs`.
