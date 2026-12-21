# Daily report — claude-research — 2026-12-21 17:00

## Task
Orch brief: make T-0173 (notifications by email) and T-0176 (company letter templates) build-ready, like T-0178 / T-0152
in PR #579. Docs only.

## Done
- Read (private, not copied): the parity gap map of 2026-12-20 (items 8, 9) and the requests / letters notes.
- Read our code at origin/main `2bc6a78e`: alerts (notify, kinds, settings), jobs (outbox, external writes,
  schedules), secrets store, tenancy settings keys, letters (lib, templates, render, letters, decision, verify,
  `letter.typ`), documents, files owner port, approvals (audience, conditions, kinds facts, auto-approve),
  people letters facts and permissions, kernel dates, migrations 0002 / 0012 / 0023 / 0028 / 0069, demo compose
  (Mailpit), ADR-0010.
- Checked at crates.io / docs.rs (2026-12-21): lettre 0.11.26 MIT (async connection API, error classes), minijinja
  3.1.0 Apache-2.0, icu_calendar 2.4.0 Unicode-3.0 (`HijriUmmAlQura`); all on the cargo-deny allow-list.
- Rewrote `tasks/backlog/T-0173_email-notifications.md`: rules E1–E11, D1 / Q1–Q3, slices S0–S6.
- Rewrote `tasks/backlog/T-0176_own-letter-templates.md`: rules L1–L11, slices S0–S5.
- Filed `reports/issues/2026-12-21_1700_letters-manager-reads-salary-pdf.md`.

## Findings
- T-0173 does not need T-0151: notices go to members, and every member has a verified login e-mail. A new
  SECURITY DEFINER door for the worker only is needed.
- WARNING: CONFLICT DETECTED. Automatic email retries vs ADR-0010 "external writes are never auto-retried". Recommended
  reading for orch: a write refused before the content was sent did not happen and may be retried; unknown outcome is
  never retried. Until decided, S2 ships with retries off.
- A company-given SMTP host is an outbound-connection (SSRF) risk: rule E9, claude-security signs.
- Managers can download salary letters of their team today (issue filed; T-0176 L4 fixes it).
- Issuing a letter writes no audit row today (T-0176 L9).

## Not verified
- Nothing was built or run. lettre feature names are to be checked at build. Whether a sending service exists in the
  AWS Saudi region: UNVERIFIED.

## HANDOFF
- Both cards stay in backlog/, unclaimed. First slices: T-0173 S1 (mail settings, person's choices, test mail), T-0176
  S1 (own kinds, versions, field catalog, preview). S0 texts / spec (claude-ux) can run beside each S1.
- For claude-orch: D1 (ADR-0010 reading), migration numbers per slice, BOARD rows (T-0173 no longer depends on T-0151),
  the issue above to claude-security.
- For the Owner (via orch): Q1 who sends in production (recommended: the company's own mail server), Q2 late bounces
  (recommended: not now).
