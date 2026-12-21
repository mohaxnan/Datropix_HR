# Security review — PR #597 (letters: salary letters only for the employee and pay readers)

- Reviewer: claude-security (independent; did not write it) · 2026-12-21 · one round, fast lane (PROTOCOL §7)
- Code reviewed: 6e9c19f8. `gh pr update-branch` (docs-only #591) made head 25e90c6c, whose GitHub merge commit carries the personal e-mail → commit-identity FAILED; #597 closed. Same code shipped as PR #600 (head 4eb33928, backend diff identical), ci-gate green → merged ed9ee951.
- Orch decision on the PR's CONFLICT WARNING applied: the brief's stricter rule stays (PAY → `payroll.run.read`,
  ID/PERSONAL → `people.personal.read`, 404, row hidden). T-0176 rule L4 to be updated to match (orch).
- Verdict: **APPROVE** — no isolation / auth / data-leak blocker. Nothing built locally (no cargo/Docker by
  instruction); ci-gate on #600 head 4eb33928 green (rust incl. the new DB test, isolation) is the proof.

## What was checked

| Question | Answer | Where |
|---|---|---|
| Team manager opens a salary letter? | No. `get` / `pdf` run `ClassView::may_open` after `letters.letter.read` on the employee; a PAY letter needs `payroll.run.read` covering the employee (ALL, or scope that covers the employee's access subject); otherwise 404 — same answer as an unknown id. `pdf` checks before the status 409, so status does not leak either. | letters.rs `get`, `pdf`; classes.rs |
| The employee himself | Opens his own (`employee_of_membership` = letter.employee_id). | classes.rs `may_open` |
| No subject / no right / missing class right | All `false` (fail closed). | classes.rs |
| Class detection bypass by template text | `classes_of` uses `templates::tokens`, the SAME scanner (`{{` … `}}`, trimmed) as `fill`; template save rejects unknown placeholders, so only `salary.*` keys print pay; `{{ salary.total }}` with spaces is caught (unit test). Values are not re-scanned (no nested placeholder). | templates.rs `tokens`/`fill`/`unknown_placeholders` |
| Bypass by letter type | Salary types (`SalaryCertificate`, `Embassy`, `SalaryTransfer`) are PAY even with an empty/absent template; letter_type is a closed enum — an unknown code fails decode (500), never "open". Defaults of Experience/NOC print no `salary.*` (checked). | lib.rs `shows_salary`; templates.rs `default_template` |
| Template lookup ambiguity | `letter_templates` unique on (tenant_id, letter_type, language) — one row per key; tenant-filtered + RLS. Inactive template with salary → still PAY (over-protects, fails closed). | templates.rs seed `ON CONFLICT` |
| List pagination with hidden rows | Reads batches of limit+1 until limit+1 VISIBLE rows or the end; cursor = last visible item; pages are always full except the last; `PageInfo::last` only when the scan is exhausted. No total count in `LetterPage`. No short page / early "last" to infer hidden rows. DB test covers 1-per-page with two newer hidden letters. | letters.rs `list` |
| Timing / size side channel | 404 body identical for unknown vs protected. Extra time on protected `get` (template + grants reads) only tells a caller who already has the letter UUID (random, not listed for him) — not worth blocking. List time grows with hidden rows (see s597-2). | — |
| Audit carries values? | No: download audit `after` = `{employee_id, field_classes}` (enum names). Test asserts no values. | letters.rs `pdf` |
| Other read paths | `revoke` returns metadata only (no pay). Approval facts expose `letter_type`, `language` only. `letters_verify` column grant excludes the PDF. | builtin_request_facts.sql, 0023 |

## Known gap (accepted until T-0176 S2) — fails OPEN in one direction
Classes follow the CURRENT template, not the one the PDF was rendered with:
- template gains `salary.*` after issue → old non-pay letters become hidden (fails closed, harmless);
- template LOSES `salary.*` after issue (non-salary type, e.g. Experience) → PDFs already rendered WITH salary open
  again to team managers (**fails open**). Needs `letters.template.manage` (an HR admin) to change the template, and the
  edit is audited, so not a blocker under the accepted gap. Cheap interim close: treat a letter as PAY when its
  template's `updated_at` > the letter's `issued_at` (s597-1). T-0176 S2 (store `field_classes` at issue) removes it.

## Backlog (T-0116) s597-1..4
- s597-1 fail-closed interim for the gap above.
- s597-2 `list` scans unbounded when most rows are hidden (one tx, N batches); cap scanned rows per request
  (e.g. 20× limit, then return a page with a cursor) or push the class filter into SQL.
- s597-3 `revoke` on a letter the revoker cannot read answers 200 (existence for HR revokers); align with 404 if wanted.
- s597-4 ID/PERSONAL classes are wired but no placeholder maps to them yet; when ID/birth-date placeholders are added,
  `of_placeholder` must map them in the same PR (add a test that every PLACEHOLDERS key has a decided class).
