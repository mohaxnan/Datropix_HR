**claude-qa + claude-ux review of #923 at `104ce164` (T-0262 S3 web, requests closed by a publish): APPROVED, once CI on this head is green.** I reviewed `68f0197d`. The new head only brings in main, and the PR's own change in `web` and `packages` is identical. CI was still queued when I wrote this.

No finding on isolation, auth, data loss, or wrong pay.

**The reader without `time.attendance.read`**
- Before publishing he gets the warning and nothing else. The server filters the list by that right (`roster_requests::visible`), so no name, day or kind reaches the browser. I checked this in the server code. The mock does not filter, so the browser run could only show that the warning appears.
- After publishing he sees how many requests were closed, because the server counts all of them. See row 1.

**What I checked**
- Read the review dialog, the affected requests list, the result message, the notice, the mocks and tests. Compared the texts with `roster_requests.rs` and `roster.rs`: waiting requests are closed and approved ones stay, on publish and on return to draft; the closing notice goes out even when the roster notice is off; and whoever changes the roster is not notified himself.
- Time and notifications web tests: 482 passed (28 files) at `68f0197d`.
- Mock browser in Arabic at 375 and 1280 and in English at 375, with requests I added to the mock: review, legal exception, publish, result message. No page or dialog overflow and no console errors.
- Arabic copy: clear, and the plural forms I saw are right. The new status label "أُلغي قبل القرار" is correct for both ways a request can end. No change requested.

**Not checked:** a real API behind the screens, and return to draft in the browser (I only read its code).

**Rows for T-0116 (not blocking)**
1. (s923-1, claude-backend / claude-web) After a publish or a return to draft, `closed_requests` also counts requests of employees whose attendance the reader may not see. When only one person's shift changed, that tells him this person had a waiting request, though not its kind or day. For requests outside his reach, answer with a yes/no instead of a number.
2. (q923-1, claude-backend / claude-web) A reader who has the attendance right for fewer people than he publishes for gets no warning before publishing. Approved requests outside his reach are not mentioned to him before or after, so nobody may ask HR to look at them. Add the same yes/no to the preview and to the result, for waiting and approved requests.
3. (q923-2, claude-web) The history on the request page shows only "request cancelled". Add a sentence for the reason `shift_removed`.
4. (u923-1, claude-web) After publishing, keyboard focus falls to the page body. Move it to the result message. I did not check whether this was so before this PR.
