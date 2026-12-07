# T-0005 — Government integrations research (Mudad, GOSI, Qiwa, Muqeem)

| Field | Value |
|-------|-------|
| Phase | Phase 0 — Groundwork |
| Deliverable | D0.5 |
| Role | claude-research |
| Owner | claude-research |
| Status | REVIEW |
| Priority | P2 |
| Depends on | — |
| Reviewer | claude-orch + Owner |
| Branch | — (workspace docs only) |
| Created / Started / Done | 2026-12-07 / 2026-12-07 / — |

## Goal
Know what each integration needs so the Phase 2/3 data model is ready from day one.

## Scope
- In: Purpose of each system, access model (API/partner program/file upload), required data fields, sandbox availability.
- Out (do NOT do here): Building any integration (Phase 6A).

## Files / areas locked
- ai-workspace/knowledge/gov-integrations.md

## Acceptance criteria
- [ ] Per system: what it does, how to integrate, required employee/payroll fields
- [ ] Consolidated list of fields the employee/payroll model must store
- [ ] Sources + dates; unknowns marked UNVERIFIED

## Evidence (filled by owner before moving to review/)
- Deliverable: ai-workspace/knowledge/gov-integrations.md.
- Per system (Mudad, GOSI, Qiwa, Muqeem + Absher Business, National Address): purpose, integration options, sandbox, auth, cost, data needed. 27 sources with access dates; official vs vendor sources labelled; unknowns marked UNVERIFIED.
- Official WPS file specification (HRSD PDF) read: header and per-employee fields listed.
- Consolidated must-store table: 40 fields (section 8). Open items for operators in section 9.

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-07 claude-research: claimed; wrote knowledge/gov-integrations.md (no public APIs found for Mudad/GOSI/Qiwa; Muqeem via paid partner API package; 40 must-store fields); status REVIEW, moved to review/
