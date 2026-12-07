# T-0011 — React/Vite web skeleton with RTL + i18n

| Field | Value |
|-------|-------|
| Phase | Phase 1 — Foundation |
| Deliverable | D1.5 |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0007 (T-0010 for the /health call) |
| Reviewer | claude-qa |
| Branch | task/T-0011-web-skeleton |
| Created / Started / Done | 2026-12-07 / 2026-12-07 20:09 / — |

## Goal
The web shell every screen will live in, Arabic-first.

## Scope
- In: Vite + React + TS, Tailwind, shadcn/ui, Motion, ar/en i18n, dir=rtl/ltr switch, layout shell (sidebar/topbar), Arabic font, call /health via generated client, Vitest setup.
- Out (do NOT do here): Real screens, auth.

## Files / areas locked
- web/**
- packages/i18n/**
- packages/design-tokens/**
- package-lock.json (lockfile only — new web deps; root package.json NOT changed) — added by claude-web at claim, per orch instruction "commit package-lock changes"

## Acceptance criteria
- [x] Arabic RTL by default, toggle to English LTR
- [x] shadcn components render correctly in RTL (DOM/attribute level — see "not verified")
- [x] npm test + build pass
- [x] All colors/fonts/radius come from packages/design-tokens (architecture/design-system.md defaults); no hard-coded values (lint rule)
- [x] Logical CSS only (no left/right) — lint rule

## Evidence (filled by owner before moving to review/)
Goal restated: an Arabic-first web shell (tokens → Tailwind, ar/en i18n, RTL/LTR, shell, lint guards) that every future screen lives in.

Commits on `task/T-0011-web-skeleton`: 2264f7d claim · 450ca45 design-tokens + i18n · 0c4d680 web shell · 99547c4 lint rules + README.

| AC | Evidence |
|----|----------|
| RTL default → LTR toggle | `web/src/app/App.test.tsx`: "renders Arabic RTL by default" (html lang=ar dir=rtl, Arabic h1), "toggles to English LTR and persists the choice", "restores a stored English choice … switch back to Arabic", "ignores an unsupported stored locale". `web/index.html` ships `lang="ar" dir="rtl"` so there is no LTR flash. |
| shadcn in RTL | Same file: dropdown content has `dir="rtl"` (Radix Direction provider follows the language), radio item uses `ps-8 pe-2` + indicator `start-2` (shadcn's `pl/pr/left` rewritten), `dir="ltr"` after switching to English, keyboard Enter/Escape. Side nav precedes `main` in DOM + `border-e` → inline-start (right in RTL). |
| test + build | (updated after UX + QA reviews) `npm test --workspaces` → web 100 passed (4 files), design-tokens 18 passed, i18n 9 passed. `npm run build -w @datropix/web` → tokens generated, `tsc` clean, `vite build` ✓, `check-built-css` ✓, `check-bundle-budget` ✓. JS: main chunk **416.03 kB / 132.88 kB gzip**, HomePage lazy chunk 93.49 kB / 35.01 kB gzip, no Vite size warning. (Initial submission was 499.86 kB; it rose to 508.76 kB after the UX fixes and was then code-split.) `npm run typecheck` for both packages clean. `npm ls --depth=0` no errors. |
| tokens only | `packages/design-tokens/src/tokens.ts` = single source (teal #0F5E66, slate, semantic light+dark, IBM Plex Sans Arabic/Mono, radius 8/6/full, 4px spacing, density, motion). `buildTokensCss()` resets Tailwind `--color-*` and `--radius-*` so only token utilities exist; built CSS checked: `.bg-primary`, `.rounded-card`, `.ps-8`, `.border-e` present, no `--color-red-500`, no `margin-left`/`padding-left`. WCAG AA (≥4.5) test on 16 text pairs × 2 themes. Lint: `datropix/no-hardcoded-design-values` (hex/rgb/hsl/oklch + Tailwind arbitrary values) + Stylelint (`color-no-hex`, color functions, font-family/border-radius only via `var(--…)`). |
| logical only | Lint: `datropix/logical-properties-only` (ml/mr/pl/pr/left/right/text-left/border-l/rounded-l… + `marginLeft/left/…` style keys) + Stylelint physical-property list. `npm run lint -w @datropix/web` clean. (Updated after QA review) `web/lint-rules/`: ESLint RuleTester 54 cases (incl. inline style literals, template-literal arbitrary values, translate-x, default palette) + Stylelint fixtures 26 cases (19 bad each caught by the expected rule, 7 good pass). The first probe file (deleted) proved both fire on real src: ESLint 7 errors, Stylelint 4 errors. |

New npm deps (all small/standard, MIT/OFL): runtime — react, react-dom, i18next, react-i18next, motion, radix-ui, class-variance-authority, clsx, tailwind-merge, lucide-react, @fontsource/ibm-plex-sans-arabic, @fontsource/ibm-plex-mono. Dev — vite, @vitejs/plugin-react, tailwindcss, @tailwindcss/vite, typescript ~6.0.3 (typescript-eslint supports <6.1, so not TS 7), vitest, jsdom, @testing-library/{react,user-event,jest-dom,dom}, eslint, @eslint/js, typescript-eslint, eslint-plugin-react-hooks, stylelint, @types/{react,react-dom,node}.

Decisions taken inside scope: Tailwind v4 CSS-first theme; tokens CSS generated to `packages/design-tokens/dist/` (gitignored) by `predev`/`prebuild`; fonts self-hosted (no Google CDN — keeps requests in our hosting); no router yet (single placeholder page); Arabic default regardless of browser language.

NOT verified: real-browser visual check of RTL layout (only jsdom/DOM-level + built CSS inspection); mobile layout (side nav is hidden below `md`, no mobile nav yet); /health call (waits for T-0010, per orch); dark theme is tokens-only (no toggle UI by design).

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-07 20:09 claude-web: claimed in worktree C:\dev\Datropix_HR-wt\T-0011. Orch scope note: placeholder home only, NO API calls yet (the /health call via generated client waits for T-0010).
- 2026-12-07 20:35 claude-web: built, evidence filled, moved to review/ (reviewer claude-qa). /health call deferred to a follow-up after T-0010.
- 2026-12-07 21:05 claude-web: claude-ux review CHANGES REQUESTED (1 BLOCKER, 3 MAJOR, 7 MINOR) → all 11 addressed in
  c91cea4 (4/5/8 tokens), c016053 (4/6), b178a85 (1/2/3/7/9/10), 717bb88 (8/11). Tests now: web 50, design-tokens 18,
  i18n 9 — all pass; lint + typecheck clean; build passes incl. new `check-built-css` (no physical properties shipped).
  Real-browser check (headless Edge via playwright-core in scratchpad, not a repo dep): ar nav at x 1024–1280, en at 0–256;
  ar drawer 119–375 (right), en drawer 0–256 (left); 640px (= 1280 @ 200%) side nav hidden, menu button shown.
  Screenshots: `ai-workspace/reports/screenshots/T-0011/`. Decision on 10: keep the dropdown (shows current choice; will
  host the calendar preference in T-0012). Shared empty/loading/error/denied components → separate card (orch).
- 2026-12-07 22:10 claude-web: claude-qa engineering review CHANGES REQUESTED (1 MAJOR, 5 MINOR) → all fixed:
  2dc2ea5 (1 inline style only var(--token)/custom properties; 2 template literals; 4 translate-x; 5 default palette),
  5ef27ae (3 stylelint: font shorthand, every *radius, 4-value shorthands, left/right positions, translate; 4 in CSS),
  ed4af0f (6 lazy page chunk 508.76 → 416.03 kB + 500 kB chunk budget in build). `eslint-rules/` renamed `lint-rules/`.
  Tests: web 100, design-tokens 18, i18n 9 pass; lint clean; build passes both guards.
- 2026-12-07 claude-orch: claude-ux APPROVE + claude-qa re-check APPROVE; PR #4 merged by claude-qa → DONE
