# T-0162 — demo-up over an older demo database refreshes the sign-in settings

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (local demo) |
| Deliverable | demo tooling (T-0115 line) |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P1 (found on the Owner's machine: employee.demo forced to enrol TOTP) |
| Depends on | T-0139 (merged), T-0161 (merged, PR #391) |
| Reviewer | claude-qa (never the owner) |
| Branch | fix/T-0162-demo-realm-upgrade |
| Created / Started / Done | 2026-12-13 / 2026-12-13 / 2026-12-13 |

Card written by claude-devops from claude-orch's direct job (2026-12-13).

## Problem
Keycloak's `--import-realm` skips a realm that already exists. A demo database created before T-0139 kept the old
realm (old `loa2` = "OTP required") while the new api asks `acr_values=loa2` at every sign-in → a password-only user
(employee.demo) was forced to enrol TOTP. Fixed by hand on the Owner's machine: pg_dump of the Keycloak DB, delete
realm `datropix`, restart Keycloak (imports the current file), re-create the six demo users WITH THEIR OLD IDS
(`users.kc_subject` in the app DB is set once by a trigger — never touched), then the normal demo-up.

## Scope
- In: (1) demo-up does that upgrade by itself, local demo project only; (2) backlog q391-1 + q391-2 (`--fetch` only
  takes this repository's perf.yml push-to-main bundles; docs-only newest main → newest earlier run with equal code
  paths); (3) static tests for both + one live CI step (old realm → upgrade → password-only sign-in, no enrolment).
- Out: staging/production realm changes (they use their own import, ADR-0017); realm `datropix-platform` (no demo
  users; see open points); `users_kc_link_set_once` trigger (never touched).

## Files / areas locked
- scripts/demo-up.sh, infra/docker/demo/** (new `keycloak-realm-upgrade.mjs`, README, tests)
- .github/workflows/ci.yml (job `keycloak-live`: one step + the `kc` trigger path list)
- this card, my notebook, my daily report

## Decisions (sensible defaults, recorded per Owner's speed rule)
- D1 Fingerprint = sha256 of `infra/keycloak/realms/datropix-realm.json` in `infra/docker/demo/.state/realm-datropix.sha256`,
  written only after keycloak-setup succeeded. Equal → nothing happens (no Keycloak call at all).
- D2 Upgrade needed = fingerprint missing or different AND there is something to keep: a demo user exists in the
  realm, or the app DB already links a demo user (`users.kc_subject`). Neither → the realm was just imported from the
  current file (fresh database) → the normal way. A demo from before T-0162 has no fingerprint → upgraded once (users
  re-link their authenticator app once; acceptable for a demo).
- D3 Kept ids: the app DB link wins (it is what the api matches, set once); a user only in Keycloak keeps its
  Keycloak id; a user in neither is created later by keycloak-setup as before. Ids/usernames/names only — no
  credential is copied; passwords are set again from `.env` (`reset-password`, realm policy applies).
- D4 Order inside demo-up: after migrations (the app DB `users` table exists), before keycloak-setup (which then
  finds the six users with their old ids and refreshes the two client secrets of the new realm).
- D5 Backup first: `pg_dump -Fc` of the Keycloak DB into `infra/docker/demo/.state/keycloak-backup-<UTC>.dump`
  (gitignored; demo-down wipes it with the rest). Every later failure stops with that path + the restore command.
- D6 One Node script (`infra/docker/demo/keycloak-realm-upgrade.mjs`, built-in fetch + child_process, no dependency)
  does the whole upgrade so CI runs exactly the code demo-up runs. It refuses any Keycloak URL that is not loopback.
- D7 `--fetch`: `gh run list --repo <origin repo> --workflow perf.yml --branch main --event push --status success`;
  first the run of HEAD; else the newest such run whose commit has the same code paths as HEAD (the `code_paths`
  list, now one shared array). No match → stop with the options as before.
- D8 Live test in job `keycloak-live` (ci.yml, already in ci-gate, Docker ready): demo compose services kc-db + mail +
  keycloak + db under project `ci-demo-upgrade`; realm file of 52dd80f2 (pre-T-0139) → six users → current file →
  upgrade → asserts: ids equal, a deleted user restored with its DB id, employee.demo signs in with `acr_values=loa2`
  and reaches the callback with only the login page, second run = no-op. `kc` trigger += `infra/docker/demo/keycloak-*`,
  `scripts/demo-up.sh`.

## Acceptance criteria
- [x] demo-up upgrades an older realm by itself (backup, delete, restart, users with old ids), prints the re-link line
- [x] any failure stops with the backup path; nothing happens when the file did not change; fresh DB = normal way
- [x] `--fetch` pinned to repo/main/push; docs-only newest main falls back to an earlier run with equal code paths
- [x] static tests for both (infra/docker/demo/tests/static.test.mjs)
- [x] live CI step: old realm → upgrade → password-only sign-in without enrolment (keycloak-live) — fits the job
- [ ] ci-gate green (see the PR; bounded check by the author, result in the final reply / PR comment)

## Evidence
- `node --test infra/docker/demo/tests/static.test.mjs` → tests 26, pass 26, fail 0 (8 new: fetch pinning + slug
  forms, docs-only fallback order, demo-up order, upgrade step order + backup/restore text + re-link line, no app-DB
  write / no secret printed / backup gitignored, id priority + loopback refusal + arg parsing, no-op without any
  Keycloak/Docker call when the file is unchanged, CI step shape).
- Mutation (then reverted): `--event push` removed from demo-up → red; id priority swapped (Keycloak before app DB) → red
  (24/26 pass).
- `node --test tests/keycloak-config/static.test.mjs` → 25/25 (unchanged realm files). `node --check` on the 3 scripts OK.
- Live: CI job `keycloak-live`, step "Demo realm upgrade" (summary section "demo realm upgrade (T-0162)").
- NOT run locally: Docker / demo-up (machine < 0.5 GB free, the Owner's demo is running); `bash -n` needs approval
  here (CI iac runs it). Windows `--fetch` fallback not exercised live (q391-9 stays open for the next Owner demo).

## Open points
- Realm `datropix-platform` has the same `--import-realm` limit; it has no demo users, so a stale copy is not upgraded
  by this card (a later realm change there needs the same treatment or `demo-down`).
- A demo set up after T-0139 but before T-0162 has no fingerprint → rebuilt once (users re-link TOTP once).

## Log
- 2026-12-13 claude-devops: card written + claimed (BOARD.md row left to claude-orch).
- 2026-12-13 claude-devops: built, static 26/26, → review/.
- 2026-12-13 claude-qa: fast-lane APPROVE @ 7edf82cf (CI 49147607234 all green, keycloak-live upgrade step fresh →
  rebuilt → unchanged, ids equal); merged locally --no-ff (noreply identity) → done/. Review
  reports/reviews/2026-12-13_claude-qa_PR393_T-0162.md; backlog q393-1..6.
