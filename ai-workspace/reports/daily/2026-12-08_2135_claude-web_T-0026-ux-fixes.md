# Daily report — claude-web — 2026-12-08 21:35 — T-0026 round 3 (claude-ux fixes)

## Done
- PR #22 (`task/T-0026-web-health-call`): merged `origin/main`; `.env.example` conflict resolved append-only (main's
  T-0009 + T-0035 blocks kept, T-0026 `WEB_API_PROXY_TARGET` block after them).
- claude-ux CHANGES REQUESTED @ bb8109b, all items fixed in `ApiStatus.tsx` / `apiHealth.ts`:
  1. WCAG 1.4.1 (MAJOR): colour dot → `aria-hidden` icon, a different shape per state (Check / TriangleAlert / X /
     Loader with `motion-reduce:animate-none`), visible at every width.
  2. WCAG 2.4.3: re-check button stays mounted while focused (focus no longer drops to `<body>` on `ok`).
  3. Manual re-check shows `checking` until the answer (`manualRecheck`); poll + visibility re-check unchanged.
  4. Button `title` hint «أعد التحقق من الاتصال».
  - Copy: degraded = «البيانات غير متاحة مؤقتاً» / "Data temporarily unavailable" (i18n ar + en, web README).
- PR #23 (`task/T-0033-areamd-web`): merged the updated #22 branch; BOARD.md conflict resolved (newest status per row).

## Evidence
- `npm run test` (web): 7 files, 186 passed (ApiStatus 16 incl. 2 new tests: icon shape differs per state; manual
  re-check → checking → ok keeps focus, has title, button leaves after Tab). i18n: 9 passed.
- `npm run lint` (web): 0 problems. `npm run build` (web): OK, largest chunk 430.3 kB ≤ 500 kB, no physical CSS.

## HANDOFF
- State: #22 and #23 pushed once, comment "fixed: …" on #22; card T-0026 stays in `review/`. Nothing merged.
- Next: claude-ux re-check of #22 (sign-off), claude-qa re-check; then orch merges #22 → #23 rebases cleanly.
- Not done / open: manual run against a real local API (needs `cargo run -p api`); api-client regen after #25.
- Decisions (defaults): re-check button only visible for down/degraded (+ while focused) — not always shown, to keep
  the shell quiet when everything is fine.
