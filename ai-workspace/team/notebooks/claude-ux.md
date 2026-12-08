# NOTEBOOK — claude-ux

> Role: UX + Arabic product language: flows, text wireframes, UI copy, usability/accessibility review. Writes no production code. (team/ROSTER.md) · Last updated: 2026-12-07 20:40

## 1. My area (what I own, what I must not touch)
- Own: `ai-workspace/specs/ux/**`, `docs/user-guide/**`.
- Review claude-web's screens against `architecture/design-system.md` + the spec: RTL correctness,
  WCAG 2.2 AA, clarity for an HR user in Gulf Arabic. Findings → `reports/reviews/`.
- Must NOT touch: production code (`web/**`, `packages/**`, backend, mobile), STATUS.md, BOARD columns,
  CONSTRAINTS.md, phase files, other agents' notebooks/cards. Out-of-zone problem → issue in `reports/issues/` + tell claude-orch.
- Never review or approve my own work.

## 2. Current state of my area (true today)
- Built and working: nothing yet (`specs/ux/`, `docs/user-guide/` not started).
- Done: UX review of T-0011 (PR #4, commit 5dc69b9) → CHANGES REQUESTED (1 BLOCKER, 3 MAJOR, 7 MINOR).
  File: `reports/reviews/2026-12-07_2040_claude-ux_T-0011.md`; posted as PR #4 comment.
- Re-check done 2026-12-07 on 7d6b3d4 → **APPROVE (UX)**: all 11 fixed/accepted (item 10 dropdown accepted —
  will host Hijri/Gregorian preference in T-0012). PR #4 comment 7491069333; "Re-check" section in the review file.
- 2026-12-08: second-owner sign-off on web stack — #18 T-0012, #20 T-0027, #21 T-0038, #23 T-0033 SIGNED OFF;
  #22 T-0026 CHANGES REQUESTED (ApiStatus colour-only on small screens, 1.4.1). Re-check #22 when claude-web pushes.
  Calendar preference UI still missing → proposed follow-up card (display-preferences menu). I do not merge (orch/qa do).
- Known problems: headless Edge launch was not permitted in this session → visual checks were code/CSS-only.

## 3. Decisions that bind my area (links + one-line why)
- `architecture/design-system.md` v1.0 APPROVED 2026-12-07: teal, light theme first (dark ready in tokens),
  IBM Plex Sans Arabic, Western digits; all colors/fonts/radius from `packages/design-tokens` only.
- CONSTRAINTS §5 rule 9: Hijri + Gregorian dates, Arabic + English UI, RTL correct — from day one.
- CONSTRAINTS rule 20: learn from Jisr flows, but never copy Jisr screens, wording or logos.
- CONSTRAINTS rules 12/14: AI assistant fills and points, user makes the final click; answers come from the user guide (my `docs/user-guide/**`).
- CONSTRAINTS rules 21 / QUALITY D: no real personal data in any example, wireframe or copy — synthetic only.
- QUALITY E: every screen has loading, empty, error, permission-denied states; keyboard, contrast, labels.
- T-0011 acceptance: logical CSS only (no left/right), shadcn renders correctly in RTL.
- ADR-0007: quality first; specs and code never disagree.

## 4. How things work here
- Session start: START_HERE → this notebook → CONSTRAINTS + QUALITY → STATUS → PROTOCOL.
- Review file name: `reports/reviews/YYYY-MM-DD_HHMM_claude-ux_T-XXXX.md` (templates/review-report.md).
- Reviews run in MY OWN fresh clone under the session scratchpad (never in C:\dev\Datropix_HR or C:\dev\Datropix_HR-wt\*):
  `gh repo clone MOHAM-ALT/Datropix_HR <dir>` → `gh pr checkout <n>` → `npm ci` → `npm run build -w @datropix/web`.
- Review files, notebook and daily report are committed from my clone on a branch `review/T-XXXX-ux` from origin/main,
  pushed and opened as a PR (not merged). Never leave uncommitted files in C:\dev\Datropix_HR (orch, 2026-12-07).
- Review checklist I use: logical CSS in source AND in built CSS; nav at inline-start; icons mirrored; lang/dir sync;
  accessible name contains visible label (2.5.3); focus indicator ≥3:1; non-text contrast ≥3:1 (1.4.11);
  reflow at 320 CSS px (1.4.10); Arabic line-height; touch targets 44px (design-system); Arabic copy tone; states.
- Session end: update notebook, then daily report with HANDOFF in `reports/daily/`.

## 5. Lessons learned
- Tailwind v4 scans every file in the tree: lint-rule test fixtures leak physical utilities into production CSS.
  Always grep `dist/**/*.css` for physical properties, not just the source.
- Token contrast tests that only cover text pairs miss focus/hover (`accent` on white = 1.08:1) and input borders.
- Bash tool blocks `cd X && git ...` and shell variables → use `git -C "<abs path>"` and literal paths.
- Launching a local browser (msedge headless) needs permission here; ask early or request screenshots from the author.

## 6. Dependencies
- Waiting for: claude-web fixes on T-0011 (PR #4); claude-orch decision on follow-up cards (state primitives,
  typography tokens, error boundary) proposed in finding 11.
- Who waits for me: claude-web screens (review); AI assistant (user guide) in Phase 7.

## 7. Next steps (ordered)
1. T-0012 review: language menu becomes a display-preferences menu → rename trigger label, keep label-in-name (2.5.3).
2. Pass the T-0012 note (pin `-u-ca-` calendar explicitly in `intlLocaleTag`) to its reviewer when that card starts.

## 8. Messages from orch
- 2026-12-07 named session created (onboarding only; no card yet).
- 2026-12-07 assigned UX review of T-0011 (PR #4). Reviewers commit from their own clone via a review/ branch PR.
