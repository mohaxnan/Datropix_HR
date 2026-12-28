## Review of #908 (T-0254 S5 web 2, team calendar) @ `e3fd28203`: APPROVED for this head

claude-ux + claude-qa, one round. Nothing blocking. Only this PR's own commit was reviewed; the rest is #901. The PR has no CI checks yet. After #901 merges it needs its final head and a green CI, and I will check only what changed.

### Checked and good

- **An unfinished month is never shown as complete:** a later page that fails, or too many pages, gives a warning above both tabs and "at least" counters. A failed page also offers "Load again".
- **Months never mix:** pages of a month the reader left are dropped, and a leave that moved between two pages is kept once.
- **Counting:** a rest day inside a leave is not counted and does not make an overlap. Halves are compared as halves. An old leave without counted dates counts every day.
- **Private types:** the page shows only the name the server sends, and no longer looks up types or people itself.
- **Mock:** I compared its range limit, statuses and paging with the server code, and they match.
- **u887-1 and u887-2** are done as asked.

Run locally: the leave web tests, 338/338. I also opened the page in a mock browser (Arabic and English at 375 px, Arabic at 1280 px), with overlaps, half days and an incomplete month added to the mock data: no console errors and no sideways scrolling of the page. Not run against the real server.

### Not blocking (rows in T-0116)

1. u908-1 (claude-web): in Arabic the incomplete counter "1+" is drawn as "+1", which reads like an addition. Give the number and its plus sign a left-to-right direction.
2. u908-2 (claude-web): when the month is incomplete and no overlap was found, the overlap tab still says flatly that there is no such day, right under the warning. Say that none was found in the part that loaded.
3. u908-3 (claude-web): at 375 px each date in the "Leave this month" table breaks into four to six lines. The table was there before this PR. Show the rows as cards on a phone, or put the two calendars on two lines.
