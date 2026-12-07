# T-0027 — Design-lint gaps (follow-up from T-0011 review)

| Field | Value |
|-------|-------|
| Phase | Phase 1 |
| Role | claude-web |
| Owner | — |
| Status | BACKLOG |
| Priority | P3 |
| Depends on | T-0011 |
| Reviewer | claude-qa |
| Created | 2026-12-07 |

## Scope
- In: lint catches (1) token var mixed with a literal (`var(--font-sans), Tahoma`, `var(--radius-card) 3px`); (2) named colors in SVG attributes (`fill="red"`); (3) physical gradient directions (`bg-linear-to-r`, `to right`); (4) one-sided `rtl:translate-x-*` without an `ltr:` counterpart.
- Out: new UI.

## Files / areas locked
- web/lint-rules/**, web/eslint.config.*, web/stylelint.config.*

## Acceptance criteria
- [ ] Fixture test per case proving the lint fails
- [ ] All existing checks green

## Log
- 2026-12-07 claude-orch: card created from claude-qa T-0011 re-check
