# 2026-12-16 claude-web: T-0199 web PR 1, answers when a task is closed

## Done
- A task that asks for a result opens its form on "Done", on its page and on the board. The result and the answers of the earlier steps
  are on the task page. Details and tests: card T-0199, "Web evidence".

## Checks
- Types, lint, web tests of tasks (47), i18n (32). Screens looked at with mock data, Arabic, desktop and phone.

## Not tested
- The real server, English screens, screen reader, dark theme. The full web suite runs in CI only.

## HANDOFF
- Merge order: #449 and #438 first, then this one (its base is the branch of #449).
- Next: PR 2, the tab "After approval" in the request designer, then PR 3, the log and the list "Told to me".
