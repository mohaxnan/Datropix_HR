# T-0033 — AREA.md maps: claude-web areas (ADR-0014)

| Field | Value |
|-------|-------|
| Phase | Phase 1 |
| Role | claude-web |
| Owner | — |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0011 |
| Reviewer | claude-ux (second reviewer in team/OWNERSHIP.md) + claude-qa |
| Created | 2026-12-07 (ADR-0014) |

## Goal
Write the `AREA.md` map for each existing area this role owns, so anyone can find a thing, see what it affects and change it safely.

## Files / areas locked (AREA.md files only, plus a link line in the folder README.md)
- web/AREA.md
- packages/i18n/AREA.md
- packages/design-tokens/AREA.md
- packages/date-utils/AREA.md

## Acceptance criteria
- [ ] Every file listed above exists and has the 6 sections of ADR-0014 §2: purpose (≤3 lines) · entry points / public interface · invariants · how to change X safely (≥2 common changes) · guarding tests · dependents
- [ ] Every test named under "guarding tests" exists (path + test name) and passes
- [ ] Every invariant is either enforced by a named test or marked "manual check"
- [ ] The folder README.md links to AREA.md (README = setup/purpose for humans; AREA.md = change map)
- [ ] No personal data, no secrets

## Log
- 2026-12-07 claude-orch: card created (split from former T-0029 after claude-qa review of PR #15)
