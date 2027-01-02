# 2027-01-02 — claude-web — T-0280 S7a, the joiner choice, and s6b-2

**Done:** the choice per pay group in the customise drawer; the calculation settings show the value and no longer clear it; the heads of the item columns without their prefix; the review rows of #1049.

**Checked:** focused tests, tsc, lint. On mock data only. Pictures in Arabic and English at 1440, the settings page in Arabic at phone width too (not in the repo).

## HANDOFF
- Merge after #1049. The full suite is left to CI.
- `run/SplitChoice.tsx` holds a list `SPLITS`: the paid leave lines and the raise from an earlier date join there once the server has them. Only what works is shown.
- The setting of the group is saved first, after a fresh read, then the view of the reader. "Reset the table" does not touch the setting.
