# packages/design-tokens/

Design tokens source → CSS variables + Tailwind theme (web) and TS constants (mobile). The only place
for colors, fonts, radius, spacing, density and motion values. Owner: claude-web.
Spec: `ai-workspace/architecture/design-system.md` §2 (defaults approved 2026-12-07).
Change map (invariants, safe changes, guarding tests): [AREA.md](AREA.md).

| File | What |
|------|------|
| `src/tokens.ts` | THE source: palette, semantic light/dark themes, fonts, radius, spacing, layout, density, motion |
| `src/css.ts` | `buildTokensCss()` → `:root` (light) + `.dark` + `[data-density="compact"]` + Tailwind `@theme` mapping |
| `src/contrast.ts` | WCAG contrast helper (tests enforce AA on every text pair, both themes) |
| `scripts/generate-css.ts` | writes `dist/tokens.css` (gitignored; the web app runs it before `dev`/`build`) |

Public interface: `import { themes, motion, ... } from '@datropix/design-tokens'` and
`@import "@datropix/design-tokens/tokens.css"` (after `@import "tailwindcss"`).

Rules:
- Components use **semantic** tokens only (`bg-primary`, `text-muted-foreground`, `rounded-card`). The raw
  palette is not exposed as utilities; Tailwind's default palette and radius scale are reset.
- New color = new semantic token in BOTH themes + a contrast pair in `test/tokens.test.ts` if it carries text.
- Must NOT go here: component code, strings, per-tenant values (tenant branding later = token overrides).

Commands: `npm run build -w @datropix/design-tokens` · `npm test -w @datropix/design-tokens` ·
`npm run typecheck -w @datropix/design-tokens`
