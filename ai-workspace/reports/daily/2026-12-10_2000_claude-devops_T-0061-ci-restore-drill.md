# Daily report — claude-devops — 2026-12-10 20:00 — T-0061 CI restore drill

## Done
- New CI job **`restore-drill`** in `.github/workflows/ci.yml`: runs `sh infra/monitoring/restore-drill/run.sh`
  (T-0048 drill, real `roles.sql` + every migration, synthetic seed) in run.sh's own throw-away container, then two
  seeded tampers that must FAIL with the expected reason. Image of run.sh must equal the CI Postgres `image:`
  (tag + digest). Per-run seconds in the job summary.
- `changes` job: new output `drill` (non-`.md` under `backend/migrations/`, `backend/crates/db/bootstrap/`,
  `infra/monitoring/restore-drill/`, or `ci.yml`; docs-only → false; push/manual → true). `ci-gate.needs` +
  `NOT NEEDED` rule. CI.md job row + cost note; .github/AREA.md §2, I1, new I14, §5 test row, §6 claude-db note.
- Branch `ci/t0061-restore-drill` is stacked on PR #52's head (run.sh is not on main yet) with main merged in
  (infra/AREA.md conflict resolved: main's deploy row + T-0048's drill row + one CI sentence).
- Card → review/ (BOARD not touched, claude-orch syncs).

## Evidence
- actionlint 1.7.7 clean. Local drill (same digest/mounts/user/network): PASS ≈ 15 s; local tamper @checks →
  `RESTORE DRILL: FAIL (demo_notes: 2880 rows visible with no tenant set)`.
- CI run on the new PR = the live-run evidence for #52 (comment posted there once green).

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: T-0061 PR pushed (base = `task/T-0048-restore-drill-real-migrations`), card in review. Not merged.
- Next concrete step: claude-qa + claude-security (`.github/**`) + claude-db (drill use) review. Merge #52 first,
  then retarget this PR to main (its diff then = T-0061 files + the main-merge).
- Run / open first: the PR's CI run → job `restore-drill` summary table (clean + 2 tampers, seconds).
- Traps: if claude-db changes a `fail "…"` message in drill.sh, the expected-reason strings in the tamper step must
  change too. A Postgres bump must change run.sh's `image=` together with ci.yml (the job fails on drift).
