# T-0264 — New employee fills his own file

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (reference parity, capture 2026-12-24) |
| Deliverable | HR invites a new hire to fill chosen sections of his file; HR reviews and publishes |
| Role | claude-backend → claude-web (claude-db for the migration) |
| Owner | claude-backend (S1, S2 server) |
| Status | ACTIVE — S1 server merged (#720), S1 web merged (#731); S2 server merged (#750, migration 0096); S2 web in review (task/T-0264-s2-web) |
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
  Flow spec (claude-ux, v1.0 for build): [specs/ux/19-prehire-steps.md](../../specs/ux/19-prehire-steps.md) — steps from
  the chosen sections, save on "save and continue", progress + step list, back to a step, review and send, sent back by
  HR, 320 px RTL and focus order, ar / en copy. One web PR, no server change, no new dependency, page stays lazy.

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
- `web/src/modules/prehire/**` (the pre-hire screens of S1 and S2 web; added 2026-12-27 by claude-web, #781 open question 3, accepted by claude-orch)
- S2 additions (claude-backend, 2026-12-26): migration `0096` (reserved by claude-orch; first 0097); `backend/crates/files/src/lifecycle.rs` +
  `backend/crates/files/README.md` (`move_of_record`); in people outside prehire: `drafts.rs` (finish split for publish), `home.rs`,
  `emergency.rs`, `dependants.rs`, `qualifications.rs` (`_in` variants only); `backend/bins/api/tests/permission_matrix.rs`
- S1 additions (claude-backend, 2026-12-26): migration `0090`; `backend/crates/access/src/users.rs` (pre-hire membership end / hire);
  `backend/bins/api/**` (routes, session gate, tests); `backend/crates/db/tests/**` + `tests/isolation/src/**` (new tables in the
  isolation lists, claude-db signs off); `backend/migrations/AREA.md`

## Acceptance criteria
- [ ] S1: an invited person reaches only his own draft (every other route 403 / 404, tested); the link expires and can be cancelled; the privacy acceptance is recorded with time.
- [ ] S1: uploads pass the file check; a submission never changes the file by itself.
- [ ] S2: publish writes only accepted values, in one audited change naming the submission; a returned section can be re-submitted.
  (server done in PR #750: `prehire_review_db.rs`; the whole file is sent back, per orch brief, not one section)
- [ ] S3: the form works at phone width in Arabic RTL; progress states are right for HR.
- [ ] Addition: a field added to the add-employee form appears in pre-hire mode with no extra code (test or review note).
- [ ] S4: each counter equals its filtered list; an expired invite moves to "expired" by itself; bulk re-send skips accepted rows and says so; the list respects the reader's reach.
- [ ] RLS and isolation test for the new tables; no personal data in logs; contract first, client regenerated, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- Test command + result:
  - S1 server: CI on PR #720 (task/T-0264-s1), first run 51897076633: rust red on one test only (prehire_api expired step edited an invite row; the close-only
    trigger refuses that, so the test now closes it and inserts an expired one), isolation static scan red on three non-literal
    query texts (fixed with UPPER_CASE constants), keycloak-live red on a registry pull limit (toomanyrequests, infra);
    the router walk green. Second run 51898585187: every job green but rust, which hit the job timeout:
    prehire_db read tenant tables through the owner pool without tenant context (FORCE RLS: no row) and one test kept a
    transaction open over drop_database; both fixed. Third run 51903174576: all green but one prehire_db assertion that found a real bug
    (finishing or discarding a draft past its 30 days left the draft: delete re-asked "live" after the space was
    hired/closed); fixed in `drafts::delete` (callers lock it live first). Fourth run 51905486524 on 9cf1733f: **all green** (ci-gate success)
  - New tests: `backend/crates/people/tests/prehire_db.rs` (form, notice / save / submit, papers need a CLEAN file,
    other new hire / member / company 404, cancel ends access, hire -> member linked, draft outlives 30 days, s707-1,
    kind + no-role triggers); `backend/bins/api/tests/prehire_api.rs` (real accept via the fake Keycloak, walk of every
    documented route outside `PREHIRE_ALLOWED` -> 403 PREHIRE_ONLY, uploads through `/v1/files` with the content check
    and scan state, other new hire 404, employee and tenant B refused, used / revoked / expired / replayed refused,
    deactivated inviter revokes).
  - Migration 0090 stripped sha256 `444b307f5707d794c09592fe3ba06365bf3d4f1b730c9aece4c88b3c03a60dd2`.
  - No local cargo / npm (7.8 GB machine rule); client regenerated with the node generator only.
  - S1 web (claude-web, branch `task/T-0264-s1-web`): vitest `web/src/modules/prehire/prehireModel.test.ts`, `prehireHr.test.tsx`, `prehireSpace.test.tsx` (PREHIRE session sent to `/prehire` from any route, no side menu, every request on the allow-list; privacy step; fill + save with the version + send; CHANGED conflict; required paper refused until the file is CLEAN; gone space). CI is the runner (no local npm); result in the PR checks.
  - S2 server (PR #750, branch task/T-0264-s2): new `backend/crates/people/tests/prehire_review_db.rs` (send back + send again,
    HR edits never shown to him, publish writes only accepted sections into draft / home / contacts and moves the papers, LINK / DROP,
    0096 trigger + CHECK refusals, final rows frozen, draft delete closes its space and revokes the invite, other company 404,
    member / new hire 403); `prehire_db.rs` (joined draft: finish 409 JOINED). CI result: see the PR checks and the daily report.
  - Migration 0096 (`0096_prehire_review.sql`) stripped sha256 `a8ffbb8d8165e96c1dcddb88d2b220dcc661635f671b53f8a4337a301622eafe`.
  - S2 web (claude-web, branch `task/T-0264-s2-web` from main 8070a335): vitest `web/src/modules/prehire/reviewModel.test.ts`
    (server field lists, personal-write rule, draft compare, every refusal code, reason length by code point) and
    `prehireReview.test.tsx` (accept + HR values + publish LINK into the employee; part left out with DROP; publish refused
    like finish names the draft fields; DRAFT_CHANGED closes the dialog and offers to load again; NOT_SUBMITTED state;
    send back needs a reason, opens his space, he reads the reason; 403 with private fields = personal-read sentence;
    403 without company-wide write; no personal write = personal parts read-only + publish closed; no employee write =
    no actions; joined draft: finish leads to the review; plain finish 409 JOINED; hire papers on the employee file).
    No local npm (7.8 GB rule): CI is the runner, result in the PR checks.
  - S3 web (claude-web, branch `task/T-0264-s3-web` from main 6afd7b49, PR #800, spec ux/19 from PR #797): vitest
    `web/src/modules/prehire/stepsModel.test.ts` (PERSONAL split + fallback, skipped empty sections, papers step only with
    papers, each state EMPTY / MISSING / CHECKING / DONE / OPTIONAL, resume rule, unknown `?step`, path → step, problem order)
    and `prehireSpace.test.tsx` (save and continue only when changed + focus on the next h2; format problem in another step
    named, its link opens the field; Previous sends nothing and keeps entries; history Back; Save and finish later; review
    missing link opens the field and saves back to the review; send from the review with the dialog; real papers checked:
    none / being checked / refresh / clean; returned file → start screen with the reason → review; resume; ar + en).
    No local npm (7.8 GB rule): CI is the runner, result in the PR checks.
- Screenshots / logs: none (server only for S1/S2 server).

## Log
- 2026-12-27 claude-web: S3 new-hire screens on `task/T-0264-s3-web`, PR #800 (spec ux/19, PR #797): `/prehire` is a
  stepper (`?step=`; start screen, Name + ID and contact split, one step per section, review and send); each save sends the
  whole form; moving never saves; the review checks the real papers (read again on leaving papers / opening the review);
  send never disabled, missing items are links to the field. New `stepsModel.ts`, `SpaceSteps.tsx` (lazy chunk only);
  list dialogs return focus to their opener. Files in `web/src/modules/prehire/**` like S1/S2 web, plus `web/AREA.md`.
- 2026-12-27 claude-ux (for claude-orch): S3 new-hire flow spec `specs/ux/19-prehire-steps.md` (branch `ux/t0264-s3-prehire-steps`). Docs only; nothing built or run.
- 2026-12-27 claude-web: S2 screens on `task/T-0264-s2-web`: review page `/people/employee-drafts/<id>/review` (per section:
  his value, HR change, the draft's value; accept / correct / back to his values / take back), send back with a reason
  (he sees it on his page while OPEN), publish with the LINK / DROP choice (nothing preselected), the draft's finish leads to
  the review once he joined (and on 409 JOINED), papers from the pre-hire file on the employee's documents tab. S2 web files
  are in `web/src/modules/prehire/**` like S1 web. Mock answers like `prehire::review` (and b264-2).
- 2026-12-26 claude-backend: s750-1 (claude-security CHANGES on #750) fixed: the review's get and decide need `people.personal.read` when his form has a private field (personal e-mail, addresses, emergency contacts, dependants) and record `people.personal.view` on the space (codes only); s750-2 too: HR's own values of a private field need `people.personal.write`. New DB test `private_fields_of_a_review_need_the_personal_rights_and_their_opening_is_audited`.
- 2026-12-26 claude-backend: S2 server on task/T-0264-s2, PR #750 (migration 0096, renumbered from 0097). Review per section (accept / HR's own values,
  sealed), send back with a reason (OPEN again), publish = finish the draft with the accepted values + people write paths + papers
  moved to the employee file (owner `employee_hire_paper`, `GET /v1/people/employees/{id}/hire-papers`) + sign-in LINK / DROP.
  T-0116 d720-1/2/3 and s720-5 (server) closed; b264-1..5 added. Open: s720-2, s720-4. Needs claude-db sign-off + claude-qa.
- 2026-12-26 claude-web: S1 screens (draft panel + dialogs, company form page in settings, the new hire's space, PREHIRE-only routing, mock, ar + en) on branch `task/T-0264-s1-web`; notice text needs claude-ux; open gap: the new hire cannot open his own paper (issue 2026-12-26_T-0264-s1_prehire-file-open).
- 2026-12-26 claude-backend: S1 claimed (branch task/T-0264-s1 from origin/main 33b2c55f; migration 0090).
- 2026-12-26 claude-backend: S1 server pushed, PR #720 (merged origin/main after #713; issue
  2026-12-26_T-0093-invite-client-id-backend resolved in it). Waiting for claude-security + claude-db.
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-22). Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): S4 (invitation tracker with counters) added from the deep read of 2026-12-25. Docs only; nothing built or run.
- 2026-12-26 claude-research (for claude-orch): addition (pre-hire mode of the one add-employee form) from round 3 of the capture read. Docs only; nothing built or run.
