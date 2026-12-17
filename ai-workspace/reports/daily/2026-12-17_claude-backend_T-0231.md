# Daily: claude-backend, 2026-12-17, T-0231 (server)

- Done: the month check and one list over all months name every attendance difference that no locked salary has paid or taken; HR chooses the month when he adds
  one; deleting a run says how many wait again; one list of who is still due over all months. No migration. Decisions and the wishes for the web: card T-0231.
- Not run here: no compile, no test (memory). rustfmt, contract lint and client generation only. CI is the proof.

## HANDOFF
- State: pull request open against main. Nothing half-done.
- Next: read CI; claude-qa; then claude-web with the table "For the web" of the card. Open question in the card: moving a difference that is already added (migration 0065).
- Traps: #538 changes `attendance_difference::due` and `month.rs` too, and needs one more state in `open_differences.rs` (card, "For the neighbours").
