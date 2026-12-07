# T-0029 — AREA.md maps: claude-backend areas (ADR-0014)

| Field | Value |
|-------|-------|
| Phase | Phase 1 |
| Role | claude-backend |
| Owner | — |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0010 |
| Reviewer | claude-qa + claude-web (second reviewer for contracts/** and packages/api-client/**) |
| Created | 2026-12-07 (ADR-0014) |

## Goal
Write the `AREA.md` map for each existing area this role owns, so anyone can find a thing, see what it affects and change it safely.

## Files / areas locked (AREA.md files only, plus a link line in the folder README.md)
- backend/crates/kernel/AREA.md
- backend/crates/runtime/AREA.md
- backend/bins/api/AREA.md
- backend/bins/worker/AREA.md
- contracts/AREA.md
- packages/api-client/AREA.md

## Acceptance criteria
- [ ] Every file listed above exists and has the 6 sections of ADR-0014 §2: purpose (≤3 lines) · entry points / public interface · invariants · how to change X safely (≥2 common changes) · guarding tests · dependents
- [ ] Every test named under "guarding tests" exists (path + test name) and passes
- [ ] Every invariant is either enforced by a named test or marked "manual check"
- [ ] The folder README.md links to AREA.md (README = setup/purpose for humans; AREA.md = change map)
- [ ] No personal data, no secrets

## Log
- 2026-12-07 claude-orch: card created (split from former T-0029 after claude-qa review of PR #15)
