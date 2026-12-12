# custody (layer 3, module `custody`) — T-0124

Custody (العهدة): the company's asset catalog, assignment of assets to employees (condition out, signed
acknowledgement by the employee in the app or the signed paper form recorded by HR), the return (condition in, LOST
allowed) and the employee's outstanding custody.

- `assets` — catalog: create / edit / retire (not while assigned), list + get with the current holder.
- `assignments` — assign (one OPEN assignment per asset), acknowledge, return, list / get.
- `clearance` — `outstanding_of(tx, employee_id)`: what the end-of-service module calls (no permission check: the
  caller checked its own); the clearance endpoint for HR and the employee.
- `demo` — synthetic demo catalog (local demo only).

Tables: `custody_assets`, `custody_assignments` (migration 0022). API: `/v1/custody/*`.
