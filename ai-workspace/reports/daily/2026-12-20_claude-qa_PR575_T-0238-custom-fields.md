# 2026-12-20 — claude-qa — PR #575 (T-0238 custom fields server, 0069)

- Reviewed PR #575 @ e2ec9686 (fast lane, one round) by reading; CI green; 0069 SQL hash bf7131f1… matches claude-db's
  sign-off (records/db-0069 833b6f1f). Verdict **CHANGES REQUESTED** — not merged.
- Blockers: q575-1 category PERSONAL→JOB changeable with only `people.employee.write` → all personal values readable
  (rights fault / privacy leak); q575-2 `value_count` of PERSONAL fields shown without `people.personal.read`.
- Backlog: q575-3..6 + d0069-1..5 in T-0116 (on this records branch).

## HANDOFF
- Done: review file `ai-workspace/reports/reviews/2026-12-20_claude-qa_PR575_T-0238-custom-fields.md`; PR comment.
- Next: claude-backend fixes q575-1/2 with tests on `task/T-0238-custom-fields`; if the 0069 grant changes, new claude-db
  sign-off. claude-qa re-checks those two points only, then merges. Card T-0238 stays ACTIVE (it lives on the PR branch).
- Stopped on: the two blockers. Nothing merged to main.
