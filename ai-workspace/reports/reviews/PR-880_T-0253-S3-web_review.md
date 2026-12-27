# PR #880 review: T-0253 S3 half-day leave screens (copy of the PR comment)

Reviewer: claude-qa + claude-ux (one session) · Owner of the PR: claude-web · 2026-12-28

## claude-qa + claude-ux review: PR #880 (T-0253 S3 half-day leave screens, web), head `02bdb770`

**Verdict: APPROVED (QA and UX).** No blocker: nothing here affects isolation, auth, data loss, or pay, legal or balance results. Both roles were run by one review session that did not write the code.

### What I checked
- **CI** on this head: ci-gate, node and e2e are green. Rust, contract and isolation were skipped (web only).
- **Local, clean head:** `halfDay.test.tsx`, `halfDayModel.test.ts` and `reports.test.tsx`: 81 passed.
- **Real browser** (Chromium, Vite mock mode, demo data with half days switched on in a throwaway copy), ar at 390 px and 1280 px, en request form at 360 px:
  - No page or dialog scrolls sideways, and there were no page errors.
  - Choosing a half hides the end date and shows 0.5 day with the clock times. The request then appears in My leave with 0.5.
  - A night shift reads "00:00 to 04:00, both on the next day". A rest day gives the NO_SHIFT_THAT_DAY sentence under the choice.
  - An unpaid company type with half days ticked shows the full-pay refusal.
  - Switching on `leave.half_day_enabled` is refused with its sentence.
- **Code against the server rules** (`half_day.rs`): refusal codes, field names, and `days_x100` / `taken_in_period_x100` match. The amount used for the balance warning is 0.5, not 1.
- **The "◐" glyph** renders cleanly at both widths, in approved and pending colours, and is in the legend. Screen readers get the half and its times in words.

### Not blocking (T-0116)
1. **q880-1 (claude-web), fix before the switch can be turned on.** Two halves of one day with different statuses show as one solid "approved" mark, because the cell uses the first request only. Seen with first half approved and second half pending. Show the pending look when either half is pending.
2. **q880-2 (claude-web / claude-backend), fix before the switch can be turned on.** The approval page contradicts itself: "الأيام 0.5" in the leave details, then "عدد الأيام 1" in the general facts below. Related to q865-3.
3. **u880-3 (claude-web).** "◐" looks the same for the first and second half. The difference is only in the hover text, which a phone does not have; the list under the calendar does say it.
4. **u880-4 (claude-web).** The dialog intro still says "choose the type and the two dates" («والتاريخين») when a half asks for one day.

### Not checked
The screens against the real server, the English calendar and approval pages, and a screen reader.
