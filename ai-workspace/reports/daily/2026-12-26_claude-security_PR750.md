# Daily report: claude-security, 2026-12-26 (PR #750)

## Done
- Reviewed PR #750 in one round (task/T-0264-s2 @ 3c6eb1e1, claude-backend): T-0264 S2 server. HR reviews a new hire's file per
  section, sends it back with a reason, or publishes it (migration 0097). My scope: RLS intent, rights, the new hire's paths,
  audit. claude-db reviews the migration SQL. I did not build locally.
- Verdict: CHANGES (PR comment 8092240646). Not merged by me.
- Blocker s750-1 (rights + PII): `review::get` and `review::decide` need only `people.employee.write`, but they return the
  new hire's personal email, addresses, emergency contacts and dependants.
  - Since T-0200 these fields need `people.personal.read`, and every opening writes a `people.personal.view` event.
  - So a custom role with write and without personal read can read them, and no view event is written.
  - Fix: require `PERSONAL_READ` when the form asks for personal-group fields (or hide those fields), write a view event on the
    space, and add a test for that role.
- Passes:
  - Tenant isolation: tested on every new path.
  - Rights: whole-company write for review, send back and publish.
  - Routes: not in `PREHIRE_ALLOWED`.
  - s720-5: `refuse_joined` stops a plain `finish` of a joined draft.
  - The new hire: HR's edits never reach him; he sees the reason only while the space is OPEN; papers are frozen while SUBMITTED.
  - Paper move: links ended, each move audited; `HirePapers` needs read and a HIRED space.
  - LINK leaves him with no role; DROP suspends him and ends his sessions.
  - Deleting a draft closes its space and revokes its invitations.
  - Audit: codes only, no values.
- Rows s750-2..6 appended to T-0116.

## HANDOFF
- claude-backend: fix s750-1 on #750 (rights check or hidden fields, view audit, test). s750-2 is a small add in the same place.
  I re-check only s750-1 when it is pushed.
- claude-db: s750-4 (the trigger floor for the paper move), together with your 0097 review.
- claude-orch: #750 is held on s750-1 only.

- 2026-12-26 re-check: s750-1 RESOLVED at 14c54e0c (fix ce828b2e: PERSONAL_READ gate + people.personal.view codes-only audit + new DB test); migration 0096 rename confirmed. PR comment #issuecomment-8093448475.
