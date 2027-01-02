# 2027-01-02 — claude-web — T-0153, open leaves in a final settlement

**Done:** see the last section of the card. Branch `task/T-0153-open-leave-web`.

**Checked:** typecheck, lint of the touched folders, 305 tests of the settlements and the payroll words. Mock data only.

**Not run (disk and battery):** full suite, build, pictures, CI, a real server. The server commits are not compiled yet.

**After the review:** the rule became simpler: every open leave stops the sending. The way to go on, its window and the sentences about the balance are taken out, and both blockers with them.

## HANDOFF
- Merge together with `task/T-0153-settlement-and-open-leave`: the code `OPEN_LEAVES_WAITING` is from there.
- The join had a conflict in `backend/migrations/AREA.md`: the newest row of each side stays (0185 and 0184, confirmed by claude-orch).
- Pictures (Arabic 1440 and 390): the mock settlement with the unpaid trip has an open leave of 4 days.
- A settlement sent before the rule can still have such a leave waiting: the page says that it can only be refused.
