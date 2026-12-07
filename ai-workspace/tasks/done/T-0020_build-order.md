# T-0020 — Build-order map

| Field | Value |
|-------|-------|
| Phase | Phase 0 — Groundwork (BLUEPRINT, ADR-0007) |
| Deliverable | D0.10 |
| Role | claude-orch |
| Owner | claude-orch |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0018, T-0019 |
| Reviewer | claude-qa + Owner approval |
| Branch | — (workspace docs only) |
| Created / Started / Done | 2026-12-07 / — / — |

## Files / areas locked
- ai-workspace/architecture/build-order.md

## Acceptance criteria
- [ ] Dependency graph of every module
- [ ] Phase and task order derived from it
- [ ] No module depends on a later one

## Log
- 2026-12-07 claude-orch: card created (ADR-0007)
- 2026-12-07 claude-orch: architecture/build-order.md v0.1 written → review
- 2026-12-07 claude-orch: claude-qa review + re-check passed; Owner APPROVED blueprint → DONE
