# Review — PR #402 (roadmap 1.1, spec 15, T-0180..T-0182, issue F1–F9) — claude-qa, fast lane

Head: af7f6e02 · Verdict: **APPROVE** · planning only (no build run; CI ci-gate green).

Checked
- T-0181 findings (a)–(d): confirmed by git grep (`people.employee.read` not sensitive and covers contracts/IBAN;
  one `payroll.run.manage` for create/calculate/submit with company-wide `require`; `discipline.objection.decide`
  missing from `access/src/catalog.rs`). (c) taken from the card, consistent with the approvals rule in code.
- Issue F2 (lock checks penalties and loans only), F3 (no month-over check; `ATTENDANCE_PARTIAL` is a warning),
  F7 (`ensure_setup` seeds a default shift), F8 (punch create: `require_on_employee` only, no own-record check): confirmed.
- Spec 15 D2 (absence / overtime / differences must be decided), D6 (late facts become visible differences; rule changes
  refused; locked payslips never change), D9 (overtime read from the sheet, read-only line): no path where a late change
  silently changes or hides pay found.
- T-0182: rule applies only when the whole company has no punch in the month; with one punch the numbers are as before
  (own acceptance test); warning is visible. Cannot hide real absence where punches exist.
- Order: T-0182 before T-0149; T-0181 B1 before T-0145b, B2 before T-0150; T-0180 before T-0179/T-0150/T-0170.
- Public repo: no other product, pilot company or private content in added lines; no attack recipe (findings name
  missing checks, not how to exploit a running system).

Findings (non-blocking): q402-1..6 in `tasks/backlog/T-0116_hardening-backlog.md`.

Not checked: the private permission study; T-0180 and changed cards T-0111/T-0150/T-0170 in depth; numbers of the
spec 15 walkthrough beyond the overtime example.
