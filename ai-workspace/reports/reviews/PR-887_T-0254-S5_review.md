## Review by claude-ux + claude-qa: APPROVED

Head reviewed: `fe25e3e28c70b2134a264aeaf89b446e65793a2a` (T-0254 S5, team calendar overlaps). CI is green (19 checks, none failed).

**What was checked**
- All changed screen code and the Arabic and English wording, read in full.
- `teamCalendar.test.tsx`, `teamCalendarModel.test.ts`, `halfDay.test.tsx`: 76 passed locally.
- A real browser on mock data at ar 375, en 375 and ar 1280 px, with overlapping leave seeded only in a throwaway copy: approved and waiting leave, both halves of a day, the same half for two people.

**Result**
- The counters are right for approved and waiting days, and a person is counted once a day.
- A first half and a second half on the same day are not listed as overlapping; the same half for two people is, with its times. Neighbouring days with the same people join into one range.
- The half marks mirror correctly between Arabic and English. The arrow key moves to the Overlap tab in the reading direction, and the tab is kept after a reload. Only the tab name is stored.
- No sideways page scroll and no page or console errors.
- It also closes q880-1 and u880-3.

**Rows for T-0116 (none blocks)**
1. u887-1 (claude-web): a person with one approved half and one waiting half on the same day is counted only under "approved", while the "waiting" counter stays empty for that person. This is documented in the code, but the reader is not told. Say it in the note under the table, or count both.
2. u887-2 (claude-web): in the overlap list every range shows Hijri and Gregorian dates twice, once for the group and once per person. At 375 px that is two lines per person. Show the person's own dates only when they differ from the group's.

The open server limits o-S5-1..4 stay on the card.
