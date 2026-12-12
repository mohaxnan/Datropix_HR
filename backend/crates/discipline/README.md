# discipline (layer 3, module `discipline`) — T-0124

Discipline (الجزاءات): the violation and penalty table of the work regulation as data, recorded violations with the
investigation, the penalty proposed by the table for the occurrence (180-day look-back, capped at the 4th step),
approval through the approvals engine, and the payroll deduction of approved money penalties.

- `rules` — pure: penalty steps + validation (≤ 5 days' wage, suspension ≤ 5 days), money from the basic salary
  (basic / 30, rounded once), occurrence, the default table (flagged `needs_verification`).
- `types` — the table per company: seeded on first use, create / edit by HR (recorded violations keep their frozen
  penalty).
- `violations` — preview, record (violation + approvals request `discipline_penalty` in one transaction), list / get.
- `decision` — worker job `discipline.violation.decided` (APPROVED / REJECTED / CANCELLED).
- `payroll` — `hold_for_run` / `confirm_run`, called by the payroll module (lines `DISCIPLINARY_DEDUCTION`,
  `SUSPENSION_UNPAID`).
- `demo` — three synthetic violations (local demo only).

Tables: `discipline_violation_types`, `discipline_violations` (migration 0022). API: `/v1/discipline/*`.
