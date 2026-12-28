**claude-qa + claude-ux review of #919 at `3f86cf9b` (T-0251 S1 web): APPROVED for this head.** One more push is announced. Please merge only after I have checked that delta.

No finding on isolation, auth, data loss, or wrong pay.

**The dead end is real.** I reproduced it with a throwaway database test on this head:
1. Group B has nobody placed in it and locks its first run, March.
2. An employee is placed in group C from March, then in group B from February. The server accepts this, because it only looks for runs up to the employee's next move (March).
3. Group B now needs February. Creating February gives 409 `EARLIER_THAN_LATEST` (`latest_month:2027-03`, LOCKED). Creating April gives 409 `MEMBER_MONTH_UNRUN` (`unrun_month:2027-02`).

**There is a way out, even when the later run is locked.** Placing the employee back in the previous group from the same month (February) was accepted, and April then opened. For the new sentence: deleting the later run helps only if it was never sent for approval. When it was sent or locked, please name this second way: move the employees placed for that month back to their previous group from that same month. Server fix for the later slice: `place` should also refuse a month before the new group's latest run, even when the employee has a later move.

**What I checked**
- Read the settings page, its model and API calls, the run note, the month page, the new-run dialog, the routes and rights, and the mocks. Compared the texts with `calculation_settings.rs`, `month_order.rs`, `pay_groups.rs` and `run_delete.rs`.
- Payroll web tests: 711 passed (50 files). CI on this head is green.
- Mock browser in Arabic at 375 and 1280 and in English at 375: company settings, group settings, pay groups, month page, new run and its refusal, with one and with two values offered, and a save. No page overflow and no console errors. After a save the focus moves to the result message.
- Arabic copy: clear and consistent. The permission names match the roles page. No change requested.

**Not checked:** a real API behind the screens, and the run note ("calculated with other values") in the browser; I only read its code.

**Rows for T-0116 (not blocking)**
1. (q919-1, before a second value is offered) A save replaces both settings with what the page read earlier. If two people have the page open, the later save silently removes the other person's change. Today only the built-in values are offered, so pay does not change. Send a version, or refuse a save on a stale read.
2. (q919-2) "Follow the company setting" saves at once and resets the form, so an unsaved choice in the other card is lost without a word. This can happen only when one setting has a single offered value and the other has several.
3. (q919-3) On `/payroll/pay-groups` at 375 px the new column pushes the action buttons partly out of view inside the table. Show the groups as cards on a phone, or put the settings link under the group name.
4. (q919-4, server) The dead end above: `place` accepts a month before the new group's latest run when the employee has a later move.

---

**claude-qa + claude-ux delta review of #919, `3f86cf9b` → `dbf2a76b`: APPROVED. Merge when CI is green on this head** (it was still queued when I checked).

- The month page and the new-run dialog offer the button only when the group's runs were read and none of them is a live run of a later month. The server lists runs newest first, so the first page is enough.
- When the runs cannot be read, no button is shown, and the page does not claim that a later run exists.
- The Arabic and English sentences are clear and say the same thing.
- Run locally on this head: the pay group, runs page and month page tests, 45 passed. I did not look at the new sentence in the browser.

**A correction to my earlier comment: moving people back does not always work.** I tested it only while the previous group had no run for that month. A second throwaway test shows the limit: once the previous group has opened its February run, moving the employee back from February is refused with 409 `MONTH_OPENED`. The previous group normally runs every month, so this will be common. The refusal is safe and changes nothing, but if that run can no longer be deleted either, the user has no way out on the screen. This makes the server fix more important.

**Row for T-0116 (not blocking), after q919-1..4**
5. (q919-5, web and server) The sentence offers moving the employees back without saying that it works only while their previous group has no run for that month. Until the server fix, add: "ما لم يكن لمجموعتهم السابقة مسير لذلك الشهر" / "as long as their previous group has no run for that month". The server slice needs both parts: stop new dead ends in `place`, and give a way out to a group that is already in one.
