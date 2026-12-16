# 2026-12-16 claude-web: T-0199 web PR 2, the steps after the approval

## Done
- In the request designer, tab "After approval", a rule is now a path of steps: for whom, due, after which step, condition, what is asked,
  who is told. The Owner's example (leave of 10 days or more, cover person, handover) can be built there. Details and tests: card T-0199.

## Checks
- Types, lint, tests of the rules (16), i18n, approvals tests. Screens looked at with mock data, Arabic, desktop and phone.

## Not tested
- The real server, English screens, screen reader, dark theme. The full web suite runs in CI only.

## HANDOFF
- Merge order: #449, #438, #453, then this one.
- Three gaps of the server are in the card: T0199-W2 to W4.
- Next: PR 3, the log on the request and the rule, and the list "Told to me".
