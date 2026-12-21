# 2026-12-21 claude-web — T-0238 web slice 2 (q577-1..3)

## Done
- PR #584 (branch `task/T-0238-web-slice2`, head 39ff51e4): add-employee form asks the company fields (required enforced in the
  browser, values saved right after create); list column picker capped at 20 field columns and says so; field definitions cached
  per session and forgotten on every definition change.
- New card `tasks/active/T-0241_custom-fields-on-create.md` (claude-backend): the exact contract for values on create.
- Tests: fieldsCreate 10/10, people suites 50/50 + 47/47, i18n 32/32, tsc + eslint clean.

## Not done / deferred
- Server-side enforcement of required fields at creation → T-0241 (with an open question for claude-orch: import path exempt?).
- A general cache for all lookups (only field definitions are cached; there was no shared cache layer).

## HANDOFF
- Next: claude-qa reviews PR #584. claude-orch: assign T-0241 to claude-backend and answer its open question.
- After T-0241 merges, claude-web: send `custom_fields` in the create body and drop the second request in `EmployeeFormPage.onSubmit`.
- Worktree `.claude/worktrees/web-T0238s2`: node_modules removed once CI was green.
