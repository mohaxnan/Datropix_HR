# STATUS — single source of truth for "where are we now"

> Only claude-orch edits this file (after every phase change, assignment change, or Owner decision).
> Every other file links here instead of repeating the current phase.

**Last updated:** 2026-12-07 (blueprint drafts) by claude-orch
**Project location:** `C:\dev\Datropix_HR` (outside any cloud-synced folder). Private companion repo: see PRIVATE-REPO.md.

---

## Current phase

```
Strategy: ADR-0006 (private) — run alongside the pilot's existing HR system.
Rule: ADR-0007 — quality first. NO code until the BLUEPRINT is approved by the Owner.

[NOW]   Phase 0  Groundwork & decisions        — blueprint APPROVED · research in REVIEW · legal/expert questions open (no Phase 1 blocker)
[NOW]   Phase 1  Engineering foundation        ← OPEN: blueprint APPROVED by Owner 2026-12-07
[WAIT]  Phase 2  Platform core
[WAIT]  Phase 3  Connectors & unified view
[WAIT]  Phase 4  Core HR in shadow mode + comparison reports
[WAIT]  Phase 5  Mobile app
[WAIT]  Phase 6  Cutover at the pilot company
[WAIT]  Phase 7  Expansion (other companies · gov · QR forms · AI assistant)
```

## Waiting on Owner (decisions that block work)

| # | Decision | Blocks | Where |
|---|----------|--------|-------|
| ~~1~~ | DECIDED 2026-12-07 (Owner approved all recommendations) — Approve repo layout (location DONE: C:\dev\Datropix_HR) | T-0007 → all Phase 1 | decisions/ADR-0003 |
| ~~2~~ | DECIDED 2026-12-07 (Owner approved all recommendations) — Git host + account (GitHub private recommended) | T-0007, T-0013 | decisions/ADR-0003 |
| ~~3~~ | DECIDED 2026-12-07 (Owner approved all recommendations) — Approve RLS strategy | Phase 2 | decisions/ADR-0002 |
| ~~4~~ | DECIDED 2026-12-07 (Owner approved all recommendations) — Cloud: AWS Saudi (recommended, not live yet — announced Dec 2026) else Azure Saudi East; may staging (synthetic data only) run in AWS UAE meanwhile? | T-0014 | decisions/ADR-0004 + reports/analysis/2026-12-07_cloud-provider.md |
| 5 | Which tools/agents will be used besides Claude Code (if any)? | team/ROSTER.md | — |
| ~~6~~ | DECIDED 2026-12-07 (Owner approved all recommendations) — Approve ADR-0005 (API rules) + Phase 2/3 scope additions from Jisr map | Phase 2 | decisions/ADR-0005 |
| 7 | Recruitment/ATS module — in scope or not? | roadmap | IDEAS.md I-004 |
| ~~10~~ | DECIDED 2026-12-07 (Owner approved all recommendations) — Browser-runner tech: Playwright TS sidecar (recommended) vs pure Rust | T-0008 | decisions/ADR-0011 |
| ~~11~~ | DECIDED 2026-12-07 (Owner approved all recommendations) — Approve Postgres job queue (no Redis/SQS at start) | Phase 2 jobs | decisions/ADR-0010 |
| ~~12~~ | DECIDED 2026-12-07 (Owner approved all recommendations) — Design preferences: color, dark mode, font, digits (defaults exist) | web skeleton T-0011 | architecture/design-system.md §6 |
| ~~13~~ | DECIDED 2026-12-07 blueprint APPROVED — Approve the BLUEPRINT as a whole (architecture/ + specs/) | ALL of Phase 1 | architecture/README.md |
| ~~14~~ | DECIDED 2026-12-07 ACCEPTED — ADR-0013 field-level encryption (recommended: accept with blueprint) | Phase 2 PII tables | decisions/ADR-0013 |
| ~~15~~ | DECIDED 2026-12-07 — connector access design (private) | — | private repo |
| ~~16~~ | DONE 2026-12-07 (workflow scope granted, verified) — Run once in a terminal: `gh auth refresh -h github.com -s workflow` (lets agents push CI files) | T-0013 CI | T-0007 report |
| ~~8, 9~~ | DECIDED 2026-12-07 — connector access design (private) | — | private repo |

## Ready to start now (no blockers)

| Card | Role |
|------|------|
| T-0017 reference map of the incumbent system (private) | claude-jisr (after #6) |
| T-0002 Cloud provider research | claude-research |
| T-0004 PDPL checklist | claude-research |
| T-0005 Gov integrations research | claude-research |
| T-0006 Labor-law rules | claude-research |
| T-0001 Naming check | claude-research |
| T-0003 third-party API terms (private) | claude-research |

## Active work

| Card | Who | State |
|------|-----|-------|
| T-0018 / T-0020 / T-0022 blueprint drafts | claude-orch | claude-qa review done (APPROVE WITH FIXES: 4 B / 14 M / 11 m) → fixes applied → QA re-check of B1–B4, M4, M12–M14 |
| T-0019 domain model (research merged) · T-0021 specs (Phase 2/3 done; Phase 4 next) | claude-orch | ACTIVE |
| T-0002 cloud · T-0004/T-0005 PDPL+gov · T-0006 labor law | claude-research (background) | ACTIVE |

## Open issues (P1)

_None._

## Recent changes
- 2026-12-07 — ADR-0014 merged (PR #15): area ownership (team/OWNERSHIP.md), AREA.md maps, owner sign-off, fresh session per card. Owner direction given to claude-orch in the coordination chat the same day. T-0010 and T-0013 done. T-0009 in fix round after security + QA reviews.
- 2026-12-07 — Interview round 2: first value = unified view; connector access design decided (private); biometric connector in scope; CONSTRAINTS v1.4.
- 2026-12-07 — ADR-0007 quality first: planning gate, IDEAS.md, architecture/, specs/, T-0018…T-0022. CONSTRAINTS v1.3.
- 2026-12-07 — ADR-0006 (private): side-by-side strategy; new Phase 3 Connectors; phases renumbered; CONSTRAINTS v1.2.
- 2026-12-07 — claude-jisr created. Q-001 answered → reference map saved (private); Phases 2–3 scope expanded; ADR-0005 proposed.
- 2026-12-07 — Added reference-map role and private knowledge folder, T-0017, CONSTRAINTS v1.1.
- 2026-12-07 — Project moved to C:\dev\Datropix_HR (Owner decision).
- 2026-12-07 — Workspace created from the Owner's plan document (ADR-0001). Phases 0–6 defined, 16 cards in backlog.
