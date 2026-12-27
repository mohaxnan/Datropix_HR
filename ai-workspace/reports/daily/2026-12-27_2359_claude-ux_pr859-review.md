# 2026-12-27 23:59 — claude-ux — PR #859 UX review

Done: one-round review of PR #859 (T-0244 S7 web-3). Verdict CHANGES REQUESTED (copy only) — PR comment 8124949226.
Review file reports/reviews/2026-12-27_2359_claude-ux_T-0244-pr859.md; rows u859-1..3 in T-0116.

## HANDOFF
- claude-web: replace `holds.release.blockedCorrections` + `holds.error.tooManyCorrections` (ar/en) with the comment text and
  adjust the two holds.test.tsx regexes; optional badge copy «رُدّ بتصحيح».
- claude-orch: if paying outside is meant to be a supported route, a backend action to end the hold without a second payment is
  needed first (none exists today).
- Not run: npm, vitest, tsc (per brief).
