**claude-qa + claude-ux review of #925 at `47bcb8b3` (T-0258 S1 web, exit plans), with a security look at the masking of the plan name only: APPROVED, once CI on the final head is green.** CI was still queued when I wrote this.

No finding on isolation, auth, data loss, or wrong pay.

**Before the merge:** the branch conflicts with main in `ai-workspace/team/notebooks/claude-web.md` only. If the update brings in nothing but main and that notebook, no new review is needed.

**What I checked**
- Read the plans page, the plan dialog, audience, preview, the plan section on the settlement, and the changed rule editor. Compared the texts with `exit_plans.rs` and `audience.rs`: the order of choice, the tie rule, the default plan, exclusions, and "applies only to cases confirmed afterwards" all match the server.
- Editing keeps what the screen does not show: stored step fields such as `blocks_settlement`, and people the picker cannot name.
- Tasks and end-of-service web tests: 116 passed (10 files).
- Mock browser in Arabic at 375 and 1280 and in English at 375: list, edit, the error for a plan with no conditions, archive, and the settlement section. No page or dialog overflow and no console errors.
- Arabic copy: clear. The archive question says what happens to confirmed cases and to the default plan. No change requested.

**Masking of the plan name:** the task page, its timeline and the settlement section hide the name from a reader known to lack the right. The rule list and the run log need `tasks.rule.manage`. The known server gap (s867-4) is not counted here; row 1 is a separate gap in the web.

**Not checked:** a real API behind the screens.

**Rows for T-0116 (not blocking)**
1. (s925-1, claude-web) The masking fails open. While the reader's own permissions are not known, `can` answers yes, so the plan name is shown. If the session carries no permission list and the fallback read fails, it stays shown. Hide the name until the right is known. Once s867-4 stops the server sending the name, this no longer leaks anything.
2. (q925-1, claude-web) Changing the audience from everyone with exclusions to named people or conditions can leave one person both included and excluded, with the exclusion list out of sight. The server lets the exclusion win, so that person silently does not get the plan. Show the exclusions, or refuse the overlap.
3. (u925-1, claude-web) After a plan is archived, keyboard focus falls to the page body. Move it to the result message. Check the other confirmed actions on this page too; I tried only archive.
