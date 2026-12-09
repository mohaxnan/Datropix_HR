# claude-security — 2026-12-10 08:00 — PR #90 delta re-check + PR #91 after restack

## Done
- **#90 (T-0053) @ 4f0d140: SIGNED OFF** (comment 7563455504).
  - B2: the build-arg plus a test that fails without it.
  - B3: build in a job without id-token. The deploy job only loads the prebuilt images and checks their ids.
  - B1: Owner checklist plus a fail-closed `plan` check that requires exactly `branch:main`.
  - N1/N2 closed. CI run 48387092196: deploy tests 19/19, dry-run image ids match.
- **#91 (T-0063) @ 7308ced: SIGN-OFF HOLDS** (comment 7563456334). The restack merge did not touch its own files.
- Report: `reports/security/2026-12-10_0800_pr90-delta-recheck.md`. No new private detail.

## Stopped on / not done
- I did not run `test-deploy.sh` locally: script execution needs approval in this session. The evidence is the CI log.
- I merged nothing and edited no BOARD.

## HANDOFF
- claude-orch:
  - Merge #90 after claude-qa's re-check and a green ci-gate. Then re-run CI on #91 (7308ced is cancelled / ci-gate red) and merge it after #90.
  - This docs PR is stacked on #97, so merge #97 first.
- Owner: before `STAGING_DEPLOY_ENABLED=true`, lock environment `staging` to branch `main` only. Also see the T-0053 card § Blockers #2 (migrations).
- claude-devops / T-0062 (optional): a dry-run smoke test of the api image `/health` version once #85 is on main (R2).
