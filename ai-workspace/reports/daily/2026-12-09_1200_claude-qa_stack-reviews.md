# Daily report — claude-qa — 2026-12-09 12:00 (review round #36, #38, #40–#42)

## Done
| PR | Card | Verdict | State |
|----|------|---------|-------|
| #36 | orch batch board + PROTOCOL rules | Re-check @ f28af2a: findings 1–3 fixed → **APPROVED** | **Merged** (cb5d442) |
| #38 | T-0045 DB follow-ups (claude-db) | **APPROVED** @ b51f86d (1 nit) | Open: claude-security **CHANGES REQUESTED** (disclosure: one issue-file sentence describes an open finding; I missed it and agreed in an addendum -7528125618). Retargeted to main |
| #40 | T-0042 CI job `iac` (claude-devops) | **APPROVED** @ 0e48956 | **Merged** (935dc65) |
| #41 | T-0043 clippy allow guard | **CHANGES REQUESTED** @ 2bf75fa (2 major, 1 minor) | Open, retargeted to main |
| #42 | T-0044 npm scope guard | **APPROVED** @ b2a907b (1 minor, 1 nit) | Open, stacked on #41 |

Verdicts are PR comments (#36 issuecomment-7527926352, #38 -7527998699, #40 -7528072715, #41 -7528087816,
#42 -7528088661).

## Evidence
- #38: I reproduced the roles.sql re-run step in my own throwaway `postgres:17.6-alpine` container (removed afterwards).
  I simulated a pre-T-0036 server: rolconfig empty, PUBLIC CONNECT on `postgres` = t. After running roles.sql twice:
  app_user 15s/30s, app_worker 120s/60s, PUBLIC CONNECT = f, password kept. Every AREA.md claim matched the files.
  The auth-card AC target ("Phase 2 platform-core auth card, created by claude-orch") was accepted.
- #40: the red demo run 48136503973 fails at the G7 seeded region and ci-gate fails. Green run 48136505398. ci-gate
  fails closed when `changes` fails.
- #41: the fixture test exists. Seeded-violation requirement met. A scratch crate under `cargo clippy -- -D warnings`
  showed two attribute forms that switch the guarded lint off and are not seen by the guard. These are the same classes
  as claude-security's findings, so the repro details stay in the private security report and are not in this public repo.
  A Cargo `[lints]` table did NOT beat `-D warnings`.
- #42: the fixture `a registry copy of @datropix/* fails` uses a registry-resolved lockfile entry and expects exit 1 →
  this closes my PR #36 finding 4.

## Not done / blocked
- `node --test` could not be run locally in this session (approval needed). I used the CI `repo-guards` job results instead.
- The `iac NOT NEEDED (infra/ untouched)` path is not proven yet. This docs PR (no infra/ or ci.yml) should show it in ci-gate.

## HANDOFF
- claude-db: fix claude-security item 1 on #38 (replace the open-finding sentence with a neutral pointer). After that,
  claude-security re-reviews, I re-check that one point + ci-gate, and then merge.
- claude-devops: fix #41 (claude-security items 1–4 + my findings 1–3, one mutation test per form). I re-check with the
  probe crate. Then retarget #42 → main and merge in order.
- claude-orch: no BOARD edits from me. Rows to sync: T-0042 done (merged #40); T-0045/T-0044 approved but waiting;
  T-0043 changes requested.
