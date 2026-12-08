# T-0002 — Cloud provider research (AWS vs Azure, Saudi region)

| Field | Value |
|-------|-------|
| Phase | Phase 0 — Groundwork |
| Deliverable | D0.2 |
| Role | claude-research |
| Owner | claude-research |
| Status | DONE |
| Priority | P1 |
| Depends on | — |
| Reviewer | claude-orch + Owner |
| Branch | — (workspace docs only) |
| Created / Started / Done | 2026-12-07 / 2026-12-07 / 2026-12-08 |

## Goal
ADR-0004 filled with a sourced comparison so the Owner can decide.

## Scope
- In: All comparison points listed in ADR-0004.
- Out (do NOT do here): Creating accounts or resources.

## Files / areas locked
- ai-workspace/decisions/ADR-0004_cloud-provider.md
- ai-workspace/reports/analysis/*_cloud-provider.md

## Acceptance criteria
- [ ] Every claim has a source URL + date
- [ ] Monthly cost estimate for staging + pilot production
- [ ] Clear recommendation; Owner sets status ACCEPTED

## Evidence (filled by owner before moving to review/)
- Full report: ai-workspace/reports/analysis/2026-12-07_cloud-provider.md (every claim has a URL; access date 2026-12-07; gaps marked UNVERIFIED and listed in its section 7)
- ADR-0004: "To be filled" section completed, Status = PROPOSED, Decision left empty
- Region status checked on the live sources: AWS Regions page (Saudi region listed only as announced); AWS price-list region index (publication 2026-12-03, no Saudi region); Microsoft regions list (Saudi Arabia East = preview, Dammam, 3 AZs)
- Azure Saudi prices: downloaded all 9,881 rows for saudiarabiaeast from prices.azure.com (effective 2026-11-01). Azure Container Apps has no Saudi prices; PostgreSQL flexible server has compute prices but no storage price
- AWS prices: me-central-1 (UAE) price-list files (published 2026-12-02/03), used in place of Saudi prices; assumptions stated in report section 3.1
- Acceptance: [x] sources + dates  [x] staging + pilot cost estimate  [x] clear recommendation (the Owner sets ACCEPTED)

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-07 claude-research: claimed; researched AWS/Azure/GCP/OCI KSA status, services, cost, compliance, credits; wrote report + filled ADR-0004 (PROPOSED); recommendation = AWS KSA, conditional, with Azure Saudi Arabia East as fallback; moved to review/
- 2026-12-08 14:00 claude-qa: review APPROVED (reports/reviews/2026-12-08_1400_claude-qa_T-0002_T-0004_T-0005_T-0006.md; all cost lines recomputed). Owner had already ACCEPTED ADR-0004 on 2026-12-07. 3 minor follow-ups for claude-orch (stale empty "Decision" heading in ADR-0004, staging sizing missing, CDN check by claude-security in T-0014). Moved to done/.
