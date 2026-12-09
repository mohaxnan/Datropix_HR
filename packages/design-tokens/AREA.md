# AREA — `packages/design-tokens` (colors, type, radius, spacing, density, motion)

Owner: **claude-web** · Second reviewer: **claude-ux** (ai-workspace/team/OWNERSHIP.md, `packages/**`). Change map per
ADR-0014 §2. Purpose and commands: [README.md](README.md). Spec: `ai-workspace/architecture/design-system.md` §2.

## 1. Purpose
The single source of every visual value. `src/tokens.ts` → `buildTokensCss()` → `dist/tokens.css` (CSS variables +
Tailwind v4 `@theme`), so components can only use semantic tokens. Tenant branding later = token overrides here.

## 2. Entry points / public interface
| Entry | What | Who relies on it |
|-------|------|------------------|
| `src/tokens.ts` | `palette` (raw, not exposed as utilities), `colorTokenNames`, `themes.light` / `themes.dark`, `fonts`, `radius`, `spacingBase`, `layout`, `density`, `touchTargets`, `typography`, `motion` | `css.ts`, tests, later mobile |
| `src/css.ts` | `buildTokensCss()`: `:root` (light), `.dark`, `[data-density="compact"]`, `pointer: coarse` 44px controls, `:lang(ar)` line heights, `@theme` mapping + resets | `scripts/generate-css.ts` |
| `src/contrast.ts` | `relativeLuminance`, `contrastRatio` (WCAG) | tests |
| `scripts/generate-css.ts` → `dist/tokens.css` (gitignored) | `@import "@datropix/design-tokens/tokens.css"` | `web/src/styles/globals.css` (web `predev`/`prebuild` run it) |
| Utility names (`bg-primary`, `text-muted-foreground`, `bg-success-bg`, `rounded-card`, `rounded-input`, `rounded-badge`, …) | the class vocabulary | every web component |

## 3. Invariants (must never break)
| # | Invariant | Guarded by |
|---|-----------|-----------|
| D1 | Every text/background pair meets WCAG AA 4.5:1 in light and dark | `test/tokens.test.ts` → `%s theme text pairs meet WCAG AA (4.5:1)` |
| D2 | Non-text pairs (input borders, focus ring) meet 3:1 | `test/tokens.test.ts` → `%s theme non-text pairs (inputs, focus ring) meet 3:1` |
| D3 | Both themes define every semantic token, as `#RRGGBB` | `test/tokens.test.ts` → `%s theme defines every semantic token as #RRGGBB` |
| D4 | Primary color = the Owner-approved `#0F5E66` (light) | `test/tokens.test.ts` → `uses the Owner-approved primary color #0F5E66 in the light theme` |
| D5 | Tailwind default palette, radius and text scale are reset — only tokens exist as utilities | `test/tokens.test.ts` → `resets Tailwind default colors and radius so only tokens exist`, `owns the type scale (Tailwind default text scale reset) with Latin line heights` |
| D6 | Every color token maps to a utility through a CSS variable | `test/tokens.test.ts` → `maps every color token to a Tailwind utility through a CSS variable` |
| D7 | 44px controls on touch screens, for every density | `test/tokens.test.ts` → `forces 44px controls on touch screens, for every density` |
| D8 | Arabic gets looser line heights | `test/tokens.test.ts` → `gives Arabic looser line heights under :lang(ar): body 1.7, small 1.6, headings 1.4` |
| D9 | Generated CSS has no physical left/right properties | `test/tokens.test.ts` → `never uses physical left/right properties` |
| D10 | No per-tenant or company-specific values hard-coded (CONSTRAINTS rules 30–31) | **manual check** |

## 4. How to change things safely
- **Add a color:** add a semantic token name to `colorTokenNames` and a value in BOTH `themes.light` and `themes.dark`;
  if it carries text, add its pair to the contrast list in `test/tokens.test.ts`. Run
  `npm test -w @datropix/design-tokens`, then `npm run build -w @datropix/web` (regenerates `tokens.css`).
- **Change a color value:** run the contrast tests in both themes; changing `primary` needs the Owner (D4, design-system §6).
- **Change radius / spacing / type scale:** edit `tokens.ts`; check the web snapshot by eye in both languages (Arabic
  line heights differ) — visual check is **manual**. Renaming a utility (e.g. `rounded-card`) breaks every component
  using it: search `web/src` first and change them in the same PR.
- **Add a density or theme:** new block in `css.ts` + a test like `defines a compact density override`.

## 5. Guarding tests
| Test | Run |
|------|-----|
| `test/tokens.test.ts` (D1–D9) | `npm test -w @datropix/design-tokens` |
| `web/lint-rules/rules.test.js` → `no-hardcoded-design-values` (components cannot bypass tokens) | `npm test -w @datropix/web` |
| `web/scripts/check-built-css.js` (no physical CSS in the shipped bundle) | `npm run build -w @datropix/web` |

## 6. Dependents
- `web/` — every component's classes; `globals.css` imports the generated CSS. A removed or renamed token silently
  removes styling, which is why the palette reset + lint rules exist.
- Later: the mobile app (TS constants from `tokens.ts`) and tenant branding overrides.
