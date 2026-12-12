# T-0134 — Shrink the web main bundle (entry chunk at 495 of 500 kB)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (shadow mode) |
| Deliverable | web build health: unblock #329 (notifications) and #341 (reports), which both grow the shell |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE |
| Priority | P1 (two open PRs would break the 500 kB chunk budget) |
| Depends on | T-0011 (bundle budget), T-0121w (lazy namespaces) |
| Reviewer | claude-qa (FAST LANE, one round) |
| Branch | task/T-0134-web-bundle-split |
| Created / Started / Done | 2026-12-12 / 2026-12-12 / 2026-12-12 |

## Goal
The web entry ("main") chunk shrinks well below the 500 kB chunk budget (target ≤ 400 kB) without any visible change
(Arabic first, no untranslated-key flash, same behaviour), and the CI budget is lowered to ~10 % above the new size
so the gain stays.

## Scope
- In: measure the entry chunk; split / lazy-load what is safe; lower the budget; guard "no MSW in production";
  one test that a lazy namespace renders translated text in ar and en; document how a module registers its namespace.
- Out: changing shell behaviour (lazy Radix menus/dialogs behind visible triggers) → T-0116 w134-2.

## Files / areas locked
- web/vite.config.ts, web/scripts/check-bundle-budget.js, web/src/app/lazyNamespace.test.tsx (new)
- web/README.md, web/AREA.md, packages/i18n/README.md, packages/i18n/AREA.md (docs only)
- ai-workspace/tasks/backlog/T-0116_hardening-backlog.md (append 4 lines)
- NOT touched (so #329 / #341 merge without conflicts here): web/src/app/App.tsx, web/src/app/i18n.ts,
  packages/i18n/src/index.ts, packages/i18n/package.json, layout/*, common.json.

## Measurement (before) — origin/main fbd3efe4, `vite build`, per-module rendered bytes of the entry chunk
Entry `index-*.js` **494.6 kB** (157.7 kB gzip), the only start-up chunk. Rendered (pre-minify) share:
react-dom 537 k · i18next 88 k · tailwind-merge 62 k · Radix (menu, dialog, collection, popper, focus-scope,
dismissable-layer, roving-focus, …) + floating-ui + react-remove-scroll ≈ 200 k · lucide icons 33 k · react 17 k ·
app shell code (auth, App routes, layout, ui, states) ≈ 70 k · **shell strings (common + auth, ar + en) 12 k** ·
date-utils 8.5 k · openapi-fetch 12.6 k · motion 1 k. MSW: **0** (already only in `vite --mode mock`).
All 45 route pages were already `lazy()`; all 13 module namespaces were already lazy (T-0121w).

## Decisions (claude-web, Owner "speed" rule — recorded here)
1. **Split React into `vendor-react`** (Rolldown `codeSplitting.groups`, Vite 8). React is ~45 % of the start-up JS
   and changes only on a dependency bump → long-cached across deploys. The entry imports it statically, so Vite
   writes `<link rel="modulepreload">` for it in `index.html`: fetched in parallel, never delayed (checked in
   `dist/index.html`). Rolldown then also factors the modules shared by the shell and lazy pages (i18next,
   tailwind-merge, date-utils, ui) into one auto chunk (named after its first module, `date-*.js`, 114.6 kB),
   also modulepreloaded.
2. **Only React gets a named group.** A second group (i18next, react-i18next, tailwind-merge, clsx, cva) pulled
   their lazy-only parts into start-up: start-up JS +11.8 kB (506.6 vs 494.8 kB measured) → rejected.
3. **No per-language / on-demand loading of the shell strings.** Measured at 12 kB rendered for ar + en together
   (~1.4 % of the chunk); loading only the active language would save ~6 kB but adds a network round trip before
   the first paint and a load step before every language switch (flash risk). Module strings are already lazy.
4. **Budgets (measured + ~10 %):** entry chunk ≤ **180 kB** (161.0 kB), start-up JS (entry + its modulepreloads)
   ≤ **545 kB** (494.8 kB; it was implicitly ≤ 500 kB as one chunk — it now has its own explicit ceiling with the
   same 10 % headroom, so #329 / #341 fit and growth stays visible), every chunk ≤ 500 kB (unchanged).
5. **New guard: no mock code in production** — the build fails when a JS file contains `mockServiceWorker` or
   `[MSW]` (strings only MSW's browser runtime contains; probe below).
6. **Namespace registration unchanged** (no edit in index.ts / App.tsx) → #329 / #341 / future modules keep the
   existing pattern; the conflict surface with them is zero lines in code (only `T-0116` append-at-end).

## How a module registers its namespace now (written for #329, #341 and every new module)
1. `packages/i18n/locales/{ar,en}/<module>.json` — same keys in both.
2. `packages/i18n/src/<module>.ts` — `export const <module>Resources = { ar, en } as const satisfies Record<Locale, unknown>;`
3. `packages/i18n/package.json` `exports` — one line `"./<module>": "./src/<module>.ts"`.
4. `packages/i18n/src/index.ts` — append `'<module>'` to `LAZY_NAMESPACES` (one line; NOT to `resources`).
5. `packages/i18n/test/i18n.test.ts` — import + one entry in the `lazy` map.
6. `web/src/modules/<module>/use<Module>Translation.ts` — copy `modules/me/useMeTranslation.ts`: on the first render
   of the module's lazy chunk it calls `addResourceBundle` for both locales (synchronous), then
   `useTranslation('<module>')`. The first paint after `LoadingState` is already translated.
7. `web/src/app/App.tsx` — one `lazy()` line per page + one `ROUTES` line; `NavLinks` entry; nav label in `common`.
Rule: the shell (`app/`, `layout/`, `components/`) never imports a module file. A shell widget such as the #329 bell
lands in the start-up JS: keep it small (budget 180 kB entry) and lazy-load its dropdown/page.
Also in `packages/i18n/AREA.md` §4 and `web/AREA.md` §4 / W12.

## Acceptance criteria
- [x] Main (entry) chunk ≤ 400 kB → **161.0 kB** (from 494.6 kB).
- [x] No untranslated-key flash, Arabic first, no behaviour change → no source change in `src/` except a new test;
      React chunk is modulepreloaded; lazy namespace test asserts translated first render in ar + en.
- [x] MSW never in production → guarded by the build (probe: mock build fails).
- [x] CI size limit lowered to ~10 % above the new size → entry 180 kB, start-up 545 kB.
- [x] Existing suites green (CI runs the full suite; local single files below).
- [x] One test: lazy namespace renders translated text in ar and en.
- [x] Card says how a module registers its namespace.

## Evidence
- Before: `npm run build -w @datropix/web` (origin/main fbd3efe4) → `dist/assets/index-BYVPOvZy.js 494.64 kB │ gzip: 157.68 kB`;
  `check-bundle-budget: 110 chunk(s), largest index-BYVPOvZy.js 494.6 kB ≤ 500 kB`.
- After (rebased on origin/main 4fd2a5ff, incl. T-0133): `index-ZBo03spv.js 161.05 kB │ gzip: 51.98 kB`,
  `vendor-react-DIDNX9px.js 218.23 kB │ gzip: 68.15 kB`, shared `date-*.js 114.6 kB`;
  `check-bundle-budget: 114 chunk(s), largest xlsx-BN1j4uYL.js 488.4 kB ≤ 500.0 kB; entry 161.1 kB ≤ 180.0 kB;
  start-up 494.8 kB ≤ 545.0 kB (3 preloaded); no mock code`.
- `dist/index.html`: `<script type="module" src="/assets/index-*.js">` + `<link rel="modulepreload">` for
  `rolldown-runtime`, `vendor-react`, `date` (all start-up JS fetched in parallel).
- MSW probe: `vite build --mode mock` then `node web/scripts/check-bundle-budget.js` → exit 1,
  `mockApiClient-CBSt1Ckq.js contains mock code ("[MSW]") — MSW must never ship`; production build → `no mock code`.
- Tests (8 GB machine, `--maxWorkers=1`, single files): `vitest run src/app/lazyNamespace.test.tsx` → 3 passed;
  `src/app/App.test.tsx` → passed. `src/app/routing.test.tsx` → 2 timeouts (`findBy` 1 s on a cold lazy import),
  **identical on clean origin/main without this change** (checked by reverting `vite.config.ts`) → not caused here,
  T-0116 w134-3; CI decides.
- `eslint --max-warnings=0` on the 3 changed code files → clean; `tsc -p tsconfig.json` clean (part of build).
- Not verified: real-browser paint timing (no Lighthouse run); full web suite locally (CI).

## Log
- 2026-12-12 claude-web: card created from claude-orch brief, claimed, measured, done, to REVIEW. One PR, not merged.
- 2026-12-12 claude-qa: FAST LANE review APPROVE @ 9cae94c (build, budgets, mock-build guard probe → exit 1, 0 source
  maps, chunk order checked locally; `reports/reviews/2026-12-12_1930_claude-qa_PR348_T-0134.md`); claude-ux sign-off;
  ci-gate green → merged 4f205496 (T-0116 append conflict: kept both sides). DONE.
