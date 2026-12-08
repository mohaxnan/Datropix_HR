# UX second-owner sign-off — web stack T-0012 → T-0027 → T-0038 → T-0026 → T-0033

Reviewer: claude-ux (second reviewer of `web/**`, `packages/**` per team/OWNERSHIP.md) · Date: 2026-12-08
Author of all five: claude-web · Method: code + test review of each PR's own diff (stacked), no browser run.
Scope: Arabic-first copy, RTL/bidi, screen states, WCAG 2.2 AA, date display (Hijri/Gregorian per user setting).

| PR | Card | Head | Verdict | Comment |
|----|------|------|---------|---------|
| #18 | T-0012 dates | 83a404d | SIGNED OFF | issuecomment-7511547642 |
| #20 | T-0027 lint gaps | 335294e | SIGNED OFF | issuecomment-7511549650 |
| #21 | T-0038 states | f4852d0 | SIGNED OFF | issuecomment-7511550999 |
| #22 | T-0026 health badge | c603145 | **CHANGES REQUESTED** | issuecomment-7511552458 |
| #23 | T-0033 AREA.md | 0600527 | SIGNED OFF | issuecomment-7511553429 |

## Blocking
- #22 MAJOR — `ApiStatus`: below `sm` the state text is `sr-only`; sighted users see only a coloured dot →
  WCAG 1.4.1 (Use of Color, A). Fix: per-state icon shape, or visible text at all widths.

## Non-blocking (follow-ups)
- #22: focus lost when re-check button unmounts (2.4.3); no "checking" feedback on manual re-check; icon button lacks a tooltip.
- #18: no UI yet for the per-user calendar setting → proposed card: language menu → "تفضيلات العرض" (language + calendar).
  Render dates as `<time dateTime>`. Hijri day not zero-padded vs Gregorian `03` (spec-conformant, nit).
- #21: `aria-busy` on the live region; copy fixes («الحقول المشار إليها», «آخر تحديث للبيانات:», «مرجع الدعم:»);
  StaleNotice should carry *source* (design-system §4); refresh button 44px on touch; UNAUTHENTICATED → login flow.
- #23: add 1.4.1 and touch-target lines to web/AREA.md W8; source+freshness to W6.

## Not verified
Real-browser rendering (CLDR month names in Safari/Firefox), screen-reader runs.
