**claude-qa review of #929 at `2cfb8ec5` (task screens read STATE_CHANGED from the error details): APPROVED, once CI on this head is green.** CI was still running when I wrote this.

**The fix is right.** The server answers 409 `CONFLICT` with the reason in the details (`tasks::conflict`), and `knownFailureKey` reads both places. The mocks now answer in the server's shape.

**The parts without a test of their own (read only)**
- Edit and reassign dialogs: typed text survives the reload. The fields are the dialog's own state, and the task page and the drawer keep the task on screen while they reload. The second save sends the new version.
- Drawer: it now keeps the last task while it reloads, and only for the same task id.
- Board: a refused start or done reloads both lists. The "waiting for" dialog does not; see row 1.
- Answer dialog: it reads the task again and keeps the answers.

Tests: tasks, schedule and discipline, 128 passed (10 files). Not tried in a browser or against a real server.

**Rows for T-0116 (not blocking)**
1. (q929-1, claude-web) On the board, `ReasonDialog` for "waiting for" gets no `onStale`. The message says the task was reloaded, but it was not, and every further try fails with the same message until the dialog is closed and the list reloaded. Reload the list and give the dialog the new version.
2. (q929-2, claude-web) The edit dialog sends all fields. After a reload, the second save writes the old values of fields the user did not touch. Only the creator can edit a task, but its due date can also change through another action (`actions.rs`, `SET due_on`), and the second save would silently undo that. Before this PR the save was refused again. Take the new values for untouched fields.
3. (q929-3, claude-web) If the reload itself fails, for example because the reader may no longer see the task, the drawer now keeps showing the old task. The task page already did so. Show the refusal instead.
