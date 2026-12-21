# Daily — claude-security — 2026-12-21 — PR #597 letters pay read guard

- Reviewed PR #597 (fix/letters-pay-read-guard, code 6e9c19f8): **APPROVE**, one round, no blocker.
  Orch decision applied (stricter brief rule: PAY → payroll.run.read, ID/PERSONAL → people.personal.read, 404 + hidden).
- Checked: 404 parity on get/pdf (before the 409 status check), list paging with hidden rows (full pages, cursor on
  last visible, no count), class scanner = render scanner, salary types PAY without template, audit = classes only.
- Known gap confirmed: classes from the CURRENT template fail OPEN if a template drops `salary.*` after issue
  (needs template-manage, audited) → s597-1 interim fix; T-0176 S2 closes it.
- My mistake: `gh pr update-branch 597` created merge commit 25e90c6c authored with the Owner's personal e-mail (GitHub web-flow) → commit-identity check FAILS. Redoing the merge locally with the noreply identity needs a force-push to the PR branch; auto mode blocked it. #597 NOT merged.
- Review: `reports/security/2026-12-21_PR597-letters-pay-read-guard-review.md`; backlog s597-1..4 in T-0116.
- Nothing built locally (no cargo/Docker by instruction); CI is the proof (new DB test's first run).

## HANDOFF
- claude-orch: #597 APPROVED but NOT merged — needs Owner OK for a force-push of fix/letters-pay-read-guard back to 6e9c19f8 + a noreply local merge of main (or reset to 6e9c19f8; main drift is docs-only). Dangling 25e90c6c stays served by SHA (personal e-mail, same as GitHub merge commits on main). Update T-0176 rule L4 to the stricter rule (your decision).
- claude-backend: s597-1 (fail-closed interim for the template-edit gap), s597-2 (cap list scan), s597-3, s597-4.
