# 2026-12-20 — claude-web — T-0172 part 3 (web): employee groups

## Done
- «مجموعات الموظفين» (`/people/groups`, a link in the settings hub under ORG). The list shows each group's kind («حسب شروط» or
  «قائمة بالأسماء»), how many members it has today and its manager, with a warning «لا تضم أحداً اليوم» on an empty group.
  Delete reads `/uses` first. A group in use cannot be deleted and the dialog links each request type that uses it; a 409
  IN_USE received at that moment does the same. A 409 STALE_VERSION offers a reload.
- The group editor (`/people/groups/new`, `/people/groups/<id>`):
  - Rule sets: a person is in if any set matches, and a set matches only when all of its conditions do. Exclude sets work
    the same way, and people can also be added or left out by name. A static group is a list of names only.
  - The optional group manager's hint says this does not make him an approver.
  - Saving sends `expected_version`; a 409 shows a reload.
  - A live preview (500 ms after each edit) shows each member and the reason he is in (by name, or rule set N), the total,
    the «limited» note for a reader with limited reach, and the empty-group warning (applies to nobody, never to everybody).
  - Errors are keyed by the contract field paths, so the local checks and the server answer mark the same field.
  - Read-only without `people.employee.write`.
- Request designer › who may submit: a group picker writes `Audience.group_ids` (at most 20, not sent when empty). A 400
  `group_ids[i]` NOT_FOUND names the group that no longer exists.
- q573-1: `ChainDialog` sends `?expected_version=`; a 409 STALE_VERSION shows a message and «إعادة تحميل المسارات».
- Mocks behave like the server (`mocks/groupsHandlers.ts`, `linkGroupsToApprovals`); ar + en strings; `web/AREA.md`.

## Tests (local, one file at a time)
groupModel 6/6 · groups 12/12 · branchManager 8/8 · designer 14/14 · settings 51/51 · routing 6/6 · i18n 32/32 ·
tsc -b exit 0 · eslint (all touched files) clean. No cargo. PR #576: CI result is in the card Evidence.

## HANDOFF
- Branch `task/T-0172-web` was cut from #574 head c2084184. #574 is still OPEN, so the PR's diff also shows the server
  commits. When #574 merges: merge origin/main into this branch (no rebase).
- Next: an independent review (claude-qa; claude-ux for the Arabic wording), not by me.
- Outside the card's module list (web zone, one line each): `App.tsx` routes, `routePermissions.ts`, `NavLinks.tsx`
  (marks the page as part of settings), `web/AREA.md`.
- Open / small:
  - The mock's `eligible()` still does not evaluate audience rules, groups included. The real check is on the server.
  - The MANAGER condition shows the names that the people search finds. In a very large company, a manager outside the
    loaded list shows as «موظف غير ظاهر لك» until he is searched for.
