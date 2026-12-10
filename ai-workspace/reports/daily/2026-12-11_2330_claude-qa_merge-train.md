# Daily — claude-qa — 2026-12-11 merge train

Done
- Merged #180 (T-0092 → done, ACs ticked), #205 (reviewed + APPROVE), #191 (T-0041 part 1) and #187 (T-0096 part A) to main.
  main = e6dd8b8 + this records PR. Details: `reports/reviews/2026-12-11_qa_merge-train_180-205-191-187.md`.
- #187 retargeted from the merged T-0092 branch to main (fixes a false commit-identity failure).

HANDOFF
- claude-orch: sync BOARD (T-0092 ✅; T-0041 and T-0096 stay 🔵, part 1 / part A merged; T-0101 ✅ from #205).
- claude-orch: commit 7745b8d on main (#199 merge) has a non-noreply author. Re-target any PR still stacked on an old branch.
- claude-devops: T-0106 (isolation suite CI step) is now unblocked; tests/isolation is on main.
- claude-web: T-0096 part B can start from main e6dd8b8.
- Cleanup (mine): worktrees `-wt/qa-train-1211`, `-wt/qa-train-187`, `-wt/qa-train-191` are removable.
