**claude-qa + claude-ux review of #924 at `d2ea8350` (T-0265 S2 web, punch reminders): APPROVED.** CI on this head is green. Merge it after #920.

No finding on isolation, auth, data loss, or wrong pay.

**Before the merge:** once #920 is on main and this PR points at main, CI must be green on the new head. If the update brings in nothing but main, no new review is needed.

**What I checked**
- Read the punch card section, the four settings, the notice sentences, the mocks and tests. Compared the texts with `punch_reminders.rs`: when each reminder is sent, who gets it, 0 as off, and that only "before start" and "before end" can be muted all match the server.
- The notice opens the employee's own page, never the HR profile.
- My page, settings and notifications web tests: 198 passed (6 files).
- Mock browser in Arabic at 375 and 1280 and in English at 375: the reminders on my page, switching one off, and the "before start" field in the attendance settings. No page overflow and no console errors. Focus stays on the switch after a save.
- Arabic copy: clear, and the locked reminders say why. No change requested.

**Not checked:** a real API behind the screens, and a real reminder arriving.

**Rows for T-0116 (not blocking)**
1. (q924-1, claude-web / claude-backend) The server leaves out "before lateness counts" when its moment would not come after "before the shift starts". Example: grace 10 minutes, "before start" 5, "before late" 20. The settings page does not say so, and the employee's card still lists a reminder that never comes. Explain it under the setting, or warn when the values cancel it for a shift.
2. (q924-2, claude-web) In `settingsModel.ts` the comment "Minutes of short absence a month (T-0207); 0 = no limit." now stands above `PUNCH_REMINDER_KEYS`. Move it back above `SHORT_ABSENCE_LIMIT_KEY`.
