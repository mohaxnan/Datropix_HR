# Daily Report
Agent:       claude-web
Date:        2026-12-27
Time Filed:  16:30
Phase:       Phase 4 — Core HR features
Tasks:       hardening (orch brief): web start-up JS budget headroom — IN REVIEW, PR #785
Short Title: start-up JS 544.1 kB → 447.9 kB (budget 545 kB unchanged)

## What Was Done
- Goal: free start-up JS without raising the budget or changing behaviour.
- Diagnostic first: a build plugin prints the largest packages / folders of the start-up JS (`start-up report:` lines)
  and the budget check lists each start-up file. Finding: all pages were already lazy; ~190 kB raw of Radix overlay code
  (menu, popper, floating-ui, dialog, focus scope, scroll lock) came from the top-bar menus and the mobile drawer.
- Cut: `web/src/app/layout/deferredControls.tsx` loads LanguageSwitcher, AccountMenu, NotificationBell and MobileNav as
  lazy chunks right after the shell, each with an icon-sized aria-hidden placeholder. TopBar and AuthLayout use it.
- Result from CI (`node` → Build): start-up 544.1 kB → 447.9 kB (−96.2 kB), entry 166.9 kB → 91.6 kB; preloaded files 5 → 25.

- q785-5 (orch, after claude-qa APPROVE @ 904cab00): each deferred control has a quiet error boundary — a failed
  chunk load hides only that control and retries on the next navigation (`deferredControl.tsx` + test).

## Files Changed
- `web/src/app/layout/{deferredControls.tsx (new),TopBar.tsx}`, `web/src/modules/auth/AuthLayout.tsx`
- `web/src/app/App.test.tsx`, `web/src/modules/auth/auth.test.tsx` (wait for the deferred controls)
- `web/vite.config.ts` (start-up report), `web/scripts/check-bundle-budget.js` (per-file list), `web/AREA.md`
- my notebook, this report

## Decisions Made
- Placeholder instead of an inert copy of each trigger: no role, no focus, so nothing can be pressed before the menu works.
- claude-qa q785-1 (T-0116): budgets re-set to measured + ~10 % so the gain stays: entry 180 → 101 kB, start-up
  545 → 495 kB. q785-2: the per-file start-up list now prints before a failure too. q785-3: App.tsx has no static page
  import (every page is `lazy()`); its 32 kB raw are the lazy wrappers + Vite's preload lists per route — left as is.

## Issues Encountered
- Rolldown now emits ~15 tiny shared chunks (lucide icons of NavLinks, 0.3–0.6 kB) as modulepreloads. Harmless over
  HTTP/2; a later tidy could group them. Not changed here (a lucide group would pull lazy pages' icons into start-up).

## Conflicts or Warnings
- None. Not touched: web/src/modules/notifications/** (T-0173 S4), web/src/modules/people/prehire* (T-0264 S2).

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR #785 pushed; nothing run locally (no npm, machine rule); CI `node` green on 3f6f005e.
- Next concrete step: `gh pr checks 785` to ci-gate green; one review (claude-qa or claude-ux: first paint of the top bar).
- Run / open first: `gh pr checks 785`; the `start-up report:` lines in the node job's Build log.
- Traps / gotchas found: a shell control needing a Radix overlay must go through `layout/deferredControls`; tests that
  render the whole app must wait for the placeholders to go (`renderApp` in App.test shows how).
- The new budgets are tight on purpose: an in-flight PR that adds eager shell code may now fail Build; remedy = lazy cut.
