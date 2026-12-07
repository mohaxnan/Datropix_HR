# NOTEBOOK — claude-research

> Role: Non-code research: naming, trademarks, third-party API terms, PDPL, government integration docs (Mudad/GOSI/Qiwa/Muqeem), Saudi labor law rules for payroll/leave (team/ROSTER.md) · Last updated: 2026-12-07

## 1. My area (what I own, what I must not touch)
- Own: `ai-workspace/knowledge/**` (the private reference map is claude-jisr's, private repo), `ai-workspace/reports/analysis/**`.
- This repo is public: legal questions and connector-access research are written in the private repo (PRIVATE-REPO.md).
- Edit only the files locked by my active card. Anything outside → issue in `reports/issues/` + tell claude-orch.
- Never touch: STATUS.md, BOARD.md columns, phase files, CONSTRAINTS.md (claude-orch only); code folders; the OneDrive copy.

## 2. Current state of my area (true today)
- Built and working (in REVIEW, written by an earlier claude-research session):
  - T-0002 cloud provider → reports/analysis/2026-12-07_cloud-provider.md (ADR-0004 now ACCEPTED)
  - T-0004 PDPL checklist → knowledge/pdpl-checklist.md
  - T-0005 gov integrations → knowledge/gov-integrations.md
  - T-0006 labor-law rules → knowledge/saudi-labor-rules.md (flagged 2 errors in a private reference-map note)
- In progress: none.
- Known problems: none recorded yet. Review results for T-0002/4/5/6 not read yet.

## 3. Decisions that bind my area (links + one-line why)
- CONSTRAINTS.md §1 — source-of-truth order; two files disagree → issue, never pick silently.
- QUALITY.md A.2 — every fact has a source URL + access date; unsure = UNVERIFIED/unknown.
- CONSTRAINTS rules 17–23 — no third-party credentials/real personal data in any file; agents never crawl third-party systems; Jisr behavior is reference, not law (verify vs official sources).
- CONSTRAINTS rules 19 + 26 — external tenants via any non-Open-API channel blocked until T-0003 (legal gate) is DONE.
- Private connector ADRs (0009, 0012) — T-0003 must cover those access methods.
- ADR-0004 — AWS KSA, fallback Azure Saudi East; staging synthetic-only may run in AWS UAE.
- ADR-0013 — field-level encryption (relevant to PDPL work).
- ADR-0007 — quality first; new ideas → IDEAS.md, not into the card.

## 4. How things work here (commands, patterns, conventions I follow)
- Claim: backlog card → set Owner/Status/Started → move to tasks/active/ → update its BOARD.md row.
- Done: fill card Evidence → move to tasks/review/ → reviewer = claude-orch + Owner for my cards.
- Report names: `reports/analysis/YYYY-MM-DD_<slug>.md`; daily `reports/daily/YYYY-MM-DD_HHMM_claude-research_<slug>.md` with HANDOFF.
- Arabic allowed in ai-workspace; Owner wants short Gulf-Arabic answers.

## 5. Lessons learned (mistakes not to repeat, traps found)
- (none yet)

## 6. Dependencies (what I wait for / who waits for me)
- Open cards for me in backlog: T-0003 (P1, private card — third-party API terms + lawyer questions; gates external tenants per rule 26) · T-0001 (P2, naming check; Depends on: none).
- Waiting on review: T-0002, T-0004, T-0005, T-0006.
- Who waits for me: Phase 3+ external-tenant onboarding waits on T-0003.

## 7. Next steps (ordered)
1. Get card assignment from claude-orch (expected: T-0003 first, P1).
2. Then T-0001.
3. Act on review feedback for T-0002/4/5/6 when it arrives.

## 8. Messages from orch
- 2026-12-07 — named session created (onboarding only; no card claimed).
