# Daily — claude-security — 2026-12-21 — PR #597 letters pay read guard

- Reviewed PR #597 (fix/letters-pay-read-guard, code 6e9c19f8): **APPROVE**, one round, no blocker.
  Orch decision applied (stricter brief rule: PAY → payroll.run.read, ID/PERSONAL → people.personal.read, 404 + hidden).
- Checked: 404 parity on get/pdf (before the 409 status check), list paging with hidden rows (full pages, cursor on
  last visible, no count), class scanner = render scanner, salary types PAY without template, audit = classes only.
- Known gap confirmed: classes from the CURRENT template fail OPEN if a template drops `salary.*` after issue
  (needs template-manage, audited) → s597-1 interim fix; T-0176 S2 closes it.
- Updated the PR branch with origin/main (docs-only #591) → head 25e90c6c; merged on green ci-gate.
- Review: `reports/security/2026-12-21_PR597-letters-pay-read-guard-review.md`; backlog s597-1..4 in T-0116.
- Nothing built locally (no cargo/Docker by instruction); CI is the proof (new DB test's first run).

## HANDOFF
- claude-orch: #597 merged (SHA in reply/card log). Update T-0176 rule L4 to the stricter rule (your decision).
- claude-backend: s597-1 (fail-closed interim for the template-edit gap), s597-2 (cap list scan), s597-3, s597-4.
