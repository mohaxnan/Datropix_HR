# QUALITY BAR — the minimum, not the goal

The Owner's standard is "above professional". Any work below this bar is returned, no matter who
wrote it. Reviewers (claude-qa) check against this file line by line.

---

## A. How every agent works
1. **Understand before acting.** Read the card, the spec, your notebook, and the code you touch.
   Restate the goal in one line in your report.
2. **No guessing.** Every fact has a source (file, test output, official doc + date). Unsure = "unknown".
3. **Smallest correct change.** Do what the card asks, completely, and nothing else.
4. **Self-review before handing in:** reread the diff as a hostile reviewer; run all checks; list
   what you did NOT verify.
5. **Evidence, not claims.** "Done" = commands run + results pasted into the card.
6. **Leave it better documented than you found it:** notebook, folder README, context/ map.
7. **Stop and escalate** on conflict, ambiguity in money/law/permissions, or anything irreversible.
8. **Every feature card names the row IDs it closes** (field "Rows closed"; the list is named in `phases/ROADMAP_CORE_HR.md`).
   A known need without a card stands in the roadmap as a line with its row ID: never only in a chat or a report.
9. **Done = found on the screen.** A feature card is done only when a first-time user finds the function and uses it,
   without help, where he works. A server part without its screen stays open.

## B. Code
- Clear module boundaries (architecture/module-boundaries.md); a module only calls another through
  its public interface. No cross-module DB access.
- Names say what things are. No abbreviations nobody will understand in a year.
- Functions do one thing; files stay small enough to review in one sitting.
- No dead code, no commented-out code, no TODO without a card ID.
- Errors handled explicitly; one error format; no silent failures; logs with request_id, no PII in logs.
- Configuration and per-company behavior through settings / feature flags — never hard-coded for one company.
- Money: integer halalas. Instants: TIMESTAMPTZ UTC. Civil dates: DATE (+ original Hijri value when the source is Hijri). See CONSTRAINTS §6.

## C. Tests (a feature without tests is not a feature)
| Area | Required |
|------|----------|
| Every module | Unit tests for logic, integration tests for API + DB |
| Tenant data | Isolation test: tenant A can never read/write tenant B |
| Payroll / EOS / deductions / leave balances | Table-driven tests from real cases with sources; Owner-approved expected values |
| Permissions | Role × action matrix test |
| Connectors | Contract tests against recorded fixtures + alert on schema change |
| UI | Arabic RTL + English LTR render; key flows end-to-end |
CI blocks merge on any failure. Coverage is not a target; meaningful cases are.

## D. Security & privacy
- Least privilege everywhere; secrets only in the secret store; never in code, logs, or ai-workspace.
- Every mutation of sensitive data is audited (who, what, before/after, when).
- PDPL: collect only what is needed; personal data never copied into planning files or test fixtures.
- Every external input is validated; every connector response is treated as untrusted.
- SQL takes values only as bind parameters. Never build SQL text with `format!`, concatenation or interpolation of values: query text can be visible to other sessions (`pg_stat_activity`) and in logs (T-0036).

## E. Design & UX
- Arabic first, RTL correct, English complete. Consistent design tokens (no one-off colors/sizes).
- Every screen: loading, empty, error, and permission-denied states.
- Accessibility basics: keyboard, contrast, labels.

## F. Documentation
- Every folder has a README (what lives here, what must not). A parent README may cover its sub-folders
  (list them in it), unless the sub-folder has its own AREA.md — then it needs its own README (decision
  2026-12-09, T-0016 F12). Exception: `.github/` has no README — GitHub would show `.github/README.md` on the
  repository front page instead of the root README; `.github/CI.md` plays that role there (decision 2026-12-11, T-0088).
- Every decision that a future agent could question → an ADR.
- Specs updated when behavior changes — the spec and the code never disagree.

## G. Review checklist (claude-qa uses this)
- [ ] Matches the spec and the card's acceptance criteria, with evidence
- [ ] Sections B–F respected
- [ ] No scope creep; ideas moved to IDEAS.md
- [ ] Feature cards: row IDs named, and the function found on the screen by a first-time user (A.8, A.9)
- [ ] Notebook + daily report + HANDOFF written
