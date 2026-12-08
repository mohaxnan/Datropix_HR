# T-0033 — AREA.md maps: claude-web areas (ADR-0014)

| Field | Value |
|-------|-------|
| Phase | Phase 1 |
| Role | claude-web |
| Owner | claude-web |
| Status | REVIEW |
| Priority | P1 |
| Depends on | T-0011 |
| Reviewer | claude-ux (second reviewer in team/OWNERSHIP.md) + claude-qa |
| Branch | task/T-0033-areamd-web (stacked on task/T-0026-web-health-call — maps describe T-0012/T-0038/T-0026 code) |
| Created / Started | 2026-12-07 (ADR-0014) / 2026-12-08 |

## Goal
Write the `AREA.md` map for each existing area this role owns, so anyone can find a thing, see what it affects and change it safely.

## Files / areas locked (AREA.md files only, plus a link line in the folder README.md)
- web/AREA.md
- packages/i18n/AREA.md
- packages/design-tokens/AREA.md
- packages/date-utils/AREA.md

## Acceptance criteria
- [x] Every file listed above exists and has the 6 sections of ADR-0014 §2: purpose (≤3 lines) · entry points / public interface · invariants · how to change X safely (≥2 common changes) · guarding tests · dependents
- [x] Every test named under "guarding tests" exists (path + test name) and passes
- [x] Every invariant is either enforced by a named test or marked "manual check"
- [x] The folder README.md links to AREA.md (README = setup/purpose for humans; AREA.md = change map)
- [x] No personal data, no secrets

## Evidence
- **Built**: 4 maps, same layout as `infra/AREA.md` (T-0034) — header (owner + second reviewer from OWNERSHIP.md),
  §1 purpose (3 lines), §2 entry points table, §3 invariants table (# / invariant / guarded by), §4 safe changes,
  §5 guarding tests, §6 dependents. Invariants: web W1–W11, i18n L1–L7, design-tokens D1–D10, date-utils H1–H9;
  safe changes: web 6, i18n 4, tokens 4, date-utils 4. One link line added to each folder README.md.
- **Test names**: every name was copied from the `it(`/`describe(`/`ruleTester.run(` line in the file (grep), not retyped.
- **Commands (2026-12-08, worktree C:\dev\Datropix_HR-wt\claude-web)**:
  - `npm test` in packages/i18n → 9 passed · packages/design-tokens → 18 passed · packages/date-utils → 39 passed
  - `npm test` in web → 7 files, 180 passed (run for T-0026 on the same tree; this card changes only .md files)
- **Manual checks named** (no test possible today): no hard-coded JSX text / no raw `fetch` / states used on every
  screen / no personal or company data / Arabic copy quality / visual check of token changes / date-utils has no React.
- **Decision (default, reviewable)**: maps describe the code on this stacked branch (T-0012 + T-0027 + T-0038 +
  T-0026). If any of those PRs changes in review, the map is updated in that PR (ADR-0014 §2).

## Log
- 2026-12-07 claude-orch: card created (split from former T-0029 after claude-qa review of PR #15)
- 2026-12-08 claude-web: claimed, 4 maps written, moved to review/
- 2026-12-09 claude-orch: merged (PR #23); moved to done/
