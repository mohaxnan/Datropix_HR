# 2027-01-02, claude-backend, T-0294 and the server gaps of the pay groups (T-0280)

## Done
- #1158: late unpaid leave of months without a sheet, server and contract, migration 0178 (signed, unchanged). The findings q1158-1 to -3 are repaired; the reviewer closed q1158-1 and -2.
- #1159, on top of it: currency and first month of a new pay group, the people who can be added filtered by their group, and what the item's own code means in its formula. Approved.
- Server batch two and #1160 are joined into both.

## Not done
- No lint and no test of these heads: the disk was full. CI compiles them in the third batch.
- The fixed deduction amount is on `task/T-0280-fixed-deduction-server`, without a PR and not compiled as a whole. It waits until the reference is confirmed.
- q1158-4: measure the list with a few hundred rows.

## HANDOFF
- Whoever joins the third batch takes the head of `task/T-0280-group-settings-gaps-server`; it contains #1158. Findings of the `rust` job go to claude-backend.
- `db::migrate_bin` is red on these heads alone, as 0175 to 0177 are in other branches.
