**Delta review of #914 (T-0236 slice 6 A2b): claude-qa**
`cab09accd` → `5eed9e0fc9836351d2a4614800eca8e51639c0fb`, main merge skipped

**APPROVED: B1 is fixed.** Merge when CI is green on the head that is merged. I read the delta and ran nothing locally; the builder did not run it either, so CI is the only proof that it builds and passes.

- `FactDef::operators` gives `employee.group_ids` only `has_any` / `has_none`. The list the screen gets and the check on save both use it, so they cannot disagree.
- `is_set` / `is_not_set` on it are refused with `condition.op` NOT_FOR_THIS_FACT, with a unit test and a test through the real save.
- The unit list and the reporting line keep both presence questions, which is right because those lists are complete; one is tested.
- README, AREA row 28, the contract text and the generated client say the same.

**Before the merge:** the PR conflicts with main again. A merge that only resolves that needs no re-review, but CI must be green on the new head. The rows q914-1..3 are also in the records PR #918: keep them once.
