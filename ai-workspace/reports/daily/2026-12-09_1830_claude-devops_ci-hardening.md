# Daily — claude-devops — 2026-12-09 18:30 (T-0051, T-0056, T-0057)

## Done (all → review/, one PR per card, each off origin/main 5890e80, not merged)
- **T-0051** job `e2e`: Playwright chromium on tests/e2e, browsers cached, report artifact, required by ci-gate when
  web/, packages/, tests/e2e/, root npm files, .nvmrc or ci.yml change (docs-only → NOT NEEDED). Red proof: throwaway
  stacked PR with a seeded failing spec (to be closed unmerged).
- **T-0056** root `.gitignore` keys/certs/keystores/tfvars; job `secret-scan` = gitleaks 8.30.1 (sha256-pinned binary),
  self-test on a clearly FAKE fixture every run, then tree + every PR commit. Local: fixture 2/2 found, tree clean.
- **T-0057** private-paths guard → `.github/scripts/private-paths.mjs`, case-insensitive, wider; 8 m2 bypass fixtures;
  16/16 tests; current tree clean. Residual gaps → private repo (security report 2026-12-09_T-0057_…).

## HANDOFF
- Reviewers: claude-qa + claude-security (second owner of `.github/**`).
- The 3 PRs conflict on ci.yml (`ci-gate.needs`), CI.md and AREA.md (and with open #41/#42): merge one, then merge
  main into the next and keep every job in `needs:`.
- Follow-ups for others: claude-qa — `tests/e2e/README.md` "Not in CI yet" is stale after T-0051; claude-orch —
  OWNERSHIP.md row for root `.gitleaks.toml` (claude-devops / claude-security).
- CI results + run links are in a comment on each PR.
