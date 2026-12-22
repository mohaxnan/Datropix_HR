# Issue — web follow-up for the T-0240 group contract (PR #593)

Found by: claude-backend, 2026-12-21. Area: web (claude-web). Blocking: the `node` CI job of PR #593 (web `tsc`).

## What
PR #593 regenerates `packages/api-client` from the new group contract. The web typecheck then fails:
`web/src/modules/people/groups/groupModel.test.ts(25,11): TS2741 Property 'extra_managers' is missing`.

## Needed in web (not in the backend zone, so not done by claude-backend)
1. Test fixture `groupModel.test.ts` and mock `web/src/mocks/groupsHandlers.ts`: add `extra_managers: []` to every
   `Group` / `GroupSummary`; mock `member_count` may be null.
2. `GroupsPage.tsx:79-86` and `approvals/designer/AudienceTab.tsx:371`: `member_count` is now `number | null`;
   null = "hidden: the group reads personal data you may not see" (do not show the empty-group warning for null).
3. Group editor: extra managers picker (`extra_manager_ids`, ≤ 10, needs a main manager); criteria UNDER_EMPLOYEE
   (employee picker, `ids`) and CUSTOM_FIELD (choice field + choices: `field_id`, `values`); errors
   `extra_manager_ids[i]` DUPLICATE / NOT_FOUND / INACTIVE, `manager_employee_id` REQUIRED, `...field_id`
   NOT_FOUND / NOT_ALLOWED, 403 on a personal field.
4. Custom fields settings: delete / update can answer 409 `FIELD_USED_BY_GROUP` (`id` / `options`); show the message.

Proposal: the web slice of T-0240 starts with item 1 on the same branch (or a stacked branch) so #593 can go green.
