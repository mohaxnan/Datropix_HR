# T-0027 — Design-lint gaps (follow-up from T-0011 review)

| Field | Value |
|-------|-------|
| Phase | Phase 1 |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE |
| Priority | P3 |
| Depends on | T-0011 |
| Reviewer | claude-qa (+ claude-ux second reviewer for web/**) |
| Branch | task/T-0027-design-lint-gaps (stacked on task/T-0012-hijri-dates) |
| Created / Started | 2026-12-07 / 2026-12-08 |

## Scope
- In: lint catches (1) token var mixed with a literal (`var(--font-sans), Tahoma`, `var(--radius-card) 3px`); (2) named colors in SVG attributes (`fill="red"`); (3) physical gradient directions (`bg-linear-to-r`, `to right`); (4) one-sided `rtl:translate-x-*` without an `ltr:` counterpart.
- Out: new UI.

## Files / areas locked
- web/lint-rules/**, web/eslint.config.*, web/stylelint.config.*

## Acceptance criteria
- [x] Fixture test per case proving the lint fails
- [x] All existing checks green

## Evidence
- **What changed** (one line): the ESLint design rules and Stylelint config now reject the four gaps; every gap has failing fixtures plus "still allowed" fixtures.
- **(1) mixed token + literal**:
  - Stylelint: `font-family`, `*radius`, `translate` must be exactly one `var(--…)` (anchored `^…$`). Fixtures in `lint-rules/stylelint-config.test.js`: "font token + literal fallback", "radius token + literal", "translate token + literal".
  - ESLint inline style was already anchored; now proven by fixtures in `rules.test.js` › no-hardcoded-design-values › invalid: `fontFamily: "var(--font-sans), Tahoma"`, `borderRadius: "var(--radius-card) 3px"`, `` color: `var(--primary)` ``.
- **(2) SVG colors**: new `svgColor` check (ESLint) on `fill`, `stroke`, `color`, `stopColor`/`stop-color`, `floodColor`, `lightingColor`: only `currentColor | none | transparent | inherit | url(#id) | var(--token)`. Fixtures: `fill="red"`, `stroke="black"`, `stopColor="white"`, `stop-color="teal"`, `fill={"blue"}`, `color="rebeccapurple"`, `fill="#000"`, `fill="url(#fade) #abc"`. CSS `fill: red` / `stroke: black` proven caught by `color-named`. Side fix: `url(#fade)` is no longer mistaken for the hex color `#fade`.
- **(3) physical gradients**: ESLint `gradient` (`bg-linear-to-{l,r,tl,tr,bl,br}`, `bg-gradient-to-*`, `bg-linear-<angle>` except 0/180) unless both directions are stated; `gradientFunction` for `linear-gradient(to right|to top left|90deg …)` in JS strings. Stylelint: `background-image`, `mask(-image)`, `border-image(-source)`, `list-style-image` added to the left/right list, plus a horizontal-angle pattern. Valid fixtures: `bg-linear-to-b`, `bg-linear-180`, `ltr:bg-linear-to-r rtl:bg-linear-to-l`, `linear-gradient(180deg …)`.
- **(4) one-sided rtl:/ltr:**: a "needs both directions" group (translate-x, horizontal gradient) passes only with an `rtl:` token AND (`ltr:` token OR unprefixed base). Fixtures: `rtl:-translate-x-2`, `ltr:translate-x-2`, `ltr:translate-x-2 hover:ltr:translate-x-4`, `rtl:bg-linear-to-l` → fail; existing `ltr:… rtl:…` and `translate-x-2 rtl:-translate-x-2` → still pass. Note: before this card, `ltr:translate-x-2` alone also passed — now rejected.
- **Commands (2026-12-08, worktree C:\dev\Datropix_HR-wt\claude-web)**:
  - `npm test -w @datropix/web` → 5 files, **147 passed** (was 103; +44 fixtures)
  - `npm run lint -w @datropix/web` → 0 problems (the stricter rules find nothing in current src/)
- **Not covered (known, by design)**: a color passed through a variable/prop (`fill={color}`) is not judged — needs type info; conic/radial gradients are not direction-checked (no left/right meaning except `at left`, which arbitrary-value rules already block in classes and `left|right` blocks in CSS).

## Log
- 2026-12-07 claude-orch: card created from claude-qa T-0011 re-check
- 2026-12-08 claude-web: claimed, built, moved to review/

- 2026-12-09 claude-orch: merged after review + sign-offs → done (batch board update)
