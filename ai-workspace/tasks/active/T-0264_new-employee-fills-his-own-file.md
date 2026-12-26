# T-0264 — New employee fills his own file

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (reference parity, capture 2026-12-24) |
| Deliverable | HR invites a new hire to fill chosen sections of his file; HR reviews and publishes |
| Role | claude-backend → claude-web (claude-db for the migration) |
| Owner | claude-backend (S1) |
| Status | ACTIVE (S1 server) |
| Priority | P1 |
| Size | L (4 slices) |
| Depends on | T-0093 (invite and sign-in; part 3 adds `user_invites.kind` for a pre-hire kind), T-0111 (files, including its content/scan check), T-0200 (employee file); T-0159 (employee self-service) does NOT block S1: the pre-hire space is its own scope |
| Reviewer | claude-qa (each slice) · claude-security on S1 (invite link, what a not-yet-employee can reach, PDPL notice) |
| Branch | task/T-0264-<slice> |
| Created / Started / Done | 2026-12-24 / 2026-12-26 (S1) / — |

evidence: private repo, indexed in its README.md

## Goal
HR types every new file today. After this card HR creates a draft with the minimum, invites the person, and he fills the
rest himself before day one; nothing reaches the file until HR has looked at it.

## Slices (each slice = one PR)

### S1 — invite and the pre-hire space (server)
- From an employee draft HR sends an invite (email; expiry; re-send; cancel) and chooses the sections to fill: personal
  data, address, bank account, emergency contact, dependents, education, papers to upload (the company picks the list
  and which are required).
- The invited person signs in through the identity service to a pre-hire space that shows only his own draft: no
  directory, no other module. Privacy notice shown and its acceptance recorded before any data is entered.
- What he enters is stored as a submission beside the draft, not in the file.

### S2 — HR review and publish (server)
- HR sees the submission per section, with each value beside the draft's value; accepts, edits, or sends a section back
  with a note. "Publish" writes the accepted values into the file as one audited change and makes the draft a real employee
  on his start date. An expired or cancelled invite keeps what was submitted for HR, and closes the access.

### S3 — screens
- HR: invite dialog with section picker, progress (not opened / in progress / submitted / returned), review screen.
- New hire: a short step-by-step form, phone first, ar / en, save and continue later, upload from the phone camera.

### S4 — invitation tracker (added 2026-12-25)
- One list of employees by invitation state: never invited, waiting, accepted, expired, not delivered; a counter per
  state; filters by department and location; send, re-send and cancel for chosen rows.
- "Not delivered" comes from the bounce handling of T-0173; until that exists the state is not shown.
- Covers every invitation to sign in, not only the pre-hire one.

### Addition 2026-12-26 (applies to S1 and S3)
- HR's draft form is the normal add-employee form opened in a "pre-hire" mode: same fields, same server checks, no second
  form to keep in step. When a recruitment hand-over exists later, the same mode opens prefilled from the hired
  candidate (that hand-over itself stays out of this card).

## Scope
- In: the four slices.
- Out (do NOT do here): contract signature; onboarding task plans; hand-over from recruitment; government registration.

## Files / areas locked
- `backend/migrations/` (one new migration; number reserved by claude-orch)
- `backend/crates/people/**`, `backend/crates/selfservice/**`, `backend/crates/identity/**` (invite kind only), their routes
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/people/**`, `web/src/modules/me/**`, `web/src/modules/auth/**`, mocks and i18n files
- S1 additions (claude-backend, 2026-12-26): migration `0090`; `backend/crates/access/src/users.rs` (pre-hire membership end / hire);
  `backend/bins/api/**` (routes, session gate, tests); `backend/crates/db/tests/**` + `tests/isolation/src/**` (new tables in the
  isolation lists, claude-db signs off); `backend/migrations/AREA.md`

## Acceptance criteria
- [ ] S1: an invited person reaches only his own draft (every other route 403 / 404, tested); the link expires and can be cancelled; the privacy acceptance is recorded with time.
- [ ] S1: uploads pass the file check; a submission never changes the file by itself.
- [ ] S2: publish writes only accepted values, in one audited change naming the submission; a returned section can be re-submitted.
- [ ] S3: the form works at phone width in Arabic RTL; progress states are right for HR.
- [ ] Addition: a field added to the add-employee form appears in pre-hire mode with no extra code (test or review note).
- [ ] S4: each counter equals its filtered list; an expired invite moves to "expired" by itself; bulk re-send skips accepted rows and says so; the list respects the reader's reach.
- [ ] RLS and isolation test for the new tables; no personal data in logs; contract first, client regenerated, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-26 claude-backend: S1 claimed (branch task/T-0264-s1 from origin/main 33b2c55f; migration 0090).
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-22). Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): S4 (invitation tracker with counters) added from the deep read of 2026-12-25. Docs only; nothing built or run.
- 2026-12-26 claude-research (for claude-orch): addition (pre-hire mode of the one add-employee form) from round 3 of the capture read. Docs only; nothing built or run.
