# web/

React + Vite + TypeScript web app, Arabic RTL first. Owner: claude-web (skeleton: T-0011).
Specs: `ai-workspace/architecture/design-system.md`, `extensibility.md`, `repo-structure.md`.

## Commands (from the repo root)
| Command | What |
|---------|------|
| `npm install` | install all workspaces |
| `npm run dev -w @datropix/web` | dev server (regenerates design-token CSS first) |
| `npm run build -w @datropix/web` | tokens → `tsc` typecheck → `vite build` → `check-built-css` (no physical properties shipped) → `check-bundle-budget` (every JS chunk ≤ 500 kB) |
| `npm test -w @datropix/web` | Vitest (app + ESLint RuleTester + Stylelint fixture tests) |
| `npm run lint -w @datropix/web` | ESLint (incl. design-system rules) + Stylelint |
| `npm test --workspaces` | all workspace tests (web, design-tokens, i18n) |

## Layout
| Path | What |
|------|------|
| `src/app/` | `App` (lazy page routes), providers (i18n, Radix direction, Motion, `AppErrorBoundary`), `i18n.ts`, `layout/` (AppShell, SideNav, MobileNav drawer, NavLinks, TopBar) |
| `src/modules/<module>/` | one folder per product module (mirrors backend modules), each page lazy-loaded; today only `home` |
| `src/components/ui/` | shadcn/ui primitives, adapted to tokens + logical CSS (`components.json` for the CLI) |
| `src/components/common/` | shared composed components (LanguageSwitcher) |
| `src/lib/` | `cn()`; later: API client wrapper, dates, money, permissions |
| `src/styles/globals.css` | imports Tailwind + generated `@datropix/design-tokens/tokens.css` |
| `lint-rules/` | local ESLint plugin `datropix`, RuleTester tests, Stylelint fixture tests (excluded from Tailwind scanning) |
| `scripts/` | build guards: `check-built-css.js`, `check-bundle-budget.js` |

## Rules (lint-enforced; every rule has a fixture test in `lint-rules/`)
- `datropix/logical-properties-only`: no `ml/mr/pl/pr/left/right/text-left/border-l/rounded-l…` classes and no
  `marginLeft/left/…` style keys → use `ms/me/ps/pe/start/end/text-start/border-s/rounded-s`.
- RTL and movement: `translate-x-*` does not flip in RTL → only as an explicit pair
  (`ltr:translate-x-2 rtl:-translate-x-2`); `translateX()` / `translate()` strings and CSS are rejected.
  Motion's `x` animation prop is also physical: animate on the y axis or opacity, or flip `x` by direction.
- `datropix/no-hardcoded-design-values`: no hex/rgb/hsl/oklch colors, no Tailwind arbitrary values (`bg-[#…]`,
  `rounded-[3px]`, `[color:red]`, also when built in a template literal), no Tailwind default palette
  (`text-red-500`, `bg-white` — the palette is reset, so they would silently render nothing).
- Inline `style={{…}}`: only `var(--token)` values, or custom properties consumed by a utility
  (`style={{ '--progress': value }}` + `w-(--progress)`). Literals, spreads and style variables are rejected.
- Stylelint (`src/**/*.css`): no color literals; no physical properties; no `font` shorthand; `font-family` and every
  `*radius` only via token vars; no 4-value margin/padding/inset (asymmetric = physical); no `left/right` in
  background/mask/object/transform-origin positions; no horizontal translate.
- Tailwind's default palette, radius and text scales are reset: only token utilities exist.
- Every string comes from `packages/i18n` (ar + en). Direction follows the language (`<html dir>` + Radix provider).

## Must NOT go here
Hand-written API types (use `packages/api-client`, generated), hard-coded strings/colors/sizes,
company-specific code (settings/flags instead), personal data in fixtures.
