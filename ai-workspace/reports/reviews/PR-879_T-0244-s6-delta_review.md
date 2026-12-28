**Review of #879 (T-0244 S6, attendance sheet review), delta `0d8c0b752..258f5e09`: claude-qa + claude-db**
Head `258f5e0949629a11284638f656754f0850eed18a`. Read only: I ran no tests on this head, and CI was still running when I wrote this.

**APPROVED.** Merge once rust, contract and isolation are green in CI on this head. The claude-db sign-off of 0116 stands: the sha256 without comment and blank lines is still `175f59b506d82a7ebea8cfcdd26c77a48335f3f500625b6c03a85e0f50e136f3`, and 0115 is on main before it.

**The blocking point is fixed.**
- Settling or moving a difference of a sheet in review is refused (409 `IN_REVIEW`). The check reads the row again under the legal entity's lock, the same lock the decision of the chain takes, so the two cannot pass each other.
- Only an approval clears the mark. A sheet that was not approved is opened, or it is held with its mark, and pay does not read it. A settled difference written around the rule no longer confirms anything.
- The readers of confirmed sheets for pay leave out a sheet in review, and so does the list of differences added to a salary.
- Tests cover both of my cases (cancelled by the sender, rejected) up to the refused pay run, and the day is paid once after the later approval.

**The rest of the delta**
- q879-1 is done: after the pay run was sent, a rejected sheet keeps its mark. HR can open it by hand once the run is back.
- s879-1 is done: the kind has `needs_person`, checked when a chain is saved, in the designer's check, when the system would decide, and on a timeout. Money types and the other kinds of the `time` module are unchanged.
- A returned request now also reaches the attendance job. Its other kinds ignore a returned request, as before.
- The fact check and the fact catalogue have the new kind.

**Still open, as rows, none blocks:** q879-2 (screens), q879-3 (a held sheet whose run is locked has no way out), d879-1 (apply a decision again). q879-3 fails on the safe side, because pay never reads the sheet; but no late day of that month can be settled. Fix q879-3 before the setting is offered on a screen. No new rows.
