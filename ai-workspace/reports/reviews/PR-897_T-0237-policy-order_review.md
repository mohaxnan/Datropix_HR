## Review of #897 (T-0237 policy order) @ `5abc313ab`: APPROVED

claude-qa, one round. Nothing blocking. Code and tests read; I ran nothing locally. CI on this head: 16 checks passed, 5 skipped, none failed. The PR conflicts with main in the claude-backend notebook only: after that merge it needs a green CI, not a new review.

### Checked and good

- **One rule:** the save and the conflict preview place a policy with the same function (`goes_above_last`), and the test compares the preview with the report after the save.
- **Nothing is left out:** a create now takes effect at once, as a manual move did before. A manual move does nothing else than change positions and write an audit entry, so the create misses no recalculation.
- **Pay:** the overtime test shows the new rate for the named people only; the others keep theirs. The legal minimum check of the rate is unchanged.
- **Saves at the same time:** they wait for each other under the lock of the kind and get different positions.
- **Saved orders:** not touched. A change of a policy never moves it.
- **Unchanged cases:** a new policy for everybody still goes to the bottom, except for the location kind, as before.

### Not blocking (rows in T-0116)

1. q897-1 (claude-web): policies have no start date, so a new overtime policy also counts for earlier days that are not in a confirmed sheet. Before, HR had to move it up to get there; now one save does it, and nothing says so. Say it in the save dialog.
2. q897-2 (claude-backend): the policy for everybody moves one down and gets a new version without an audit entry of its own, and someone who has it open for editing gets STALE_VERSION. Put the moved policy into the audit entry of the create.
