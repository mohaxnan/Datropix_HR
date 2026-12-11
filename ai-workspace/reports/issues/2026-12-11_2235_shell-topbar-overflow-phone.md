# Issue — shell top bar overflows 8 px on a 390 px phone

- Found by: claude-web (T-0119w real-browser check), 2026-12-11
- Severity: P3 (cosmetic, horizontal scroll on phones)
- Where: `web/src/app/layout/TopBar.tsx` — the `ms-auto flex items-center gap-2` cluster (status badge, language, account menu) measures [-8, 254] px at 390 px wide, RTL. Same on every page (`/`, `/people/expiring-documents`).
- Repro: `npm --prefix web run dev -- --mode mock`, open at 390×844, `document.documentElement.scrollWidth - clientWidth` = 8.
- Suggested fix: let the cluster shrink/wrap (`min-w-0`, hide the account name below `sm`, or icon-only status badge on phones).
- Not fixed in T-0119w (outside its locks).
