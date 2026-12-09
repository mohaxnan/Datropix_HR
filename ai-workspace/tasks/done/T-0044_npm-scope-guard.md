# T-0044 — npm scope @datropix: claim + lockfile link check

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | REVIEW |
| Priority | P3 |
| Depends on | Owner claims the npm scope |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md (claude-security for .github/**) |
| Created | 2026-12-09 (claude-orch, from reviews of 2026-12-08) |
| Branch / PR | `task/T-0044-npm-scope-guard` · PR #42 (base = T-0043 branch, #41) |
| File locks | `.github/**` |

## Goal
Close the dependency-confusion risk (issue 2026-12-08_2300, claude-security).

## Acceptance criteria
- [x] CI check fails if any @datropix/* entry in package-lock.json is not a local link
- [x] Owner checklist line: claim the @datropix scope on npmjs.org (free org) — `.github/CI.md` § "Owner actions"
  (the claim itself is an Owner action, still OPEN)
- [x] Fixture test proves a lockfile with an `@datropix/*` registry copy fails (seeded lockfile fixture:
  `a registry copy of @datropix/* fails — fixture (the dependency-confusion case)` in
  `.github/scripts/npm-scope-guard.test.mjs`) — AC line added 2026-12-09 per claude-qa review nit

## Decisions (defaults taken without asking)
- Step in the `repo-guards` job (T-0043); checks EVERY tracked `package-lock.json` (`git ls-files`), today the root
  one and `contracts/tools/package-lock.json`.
- "Local link" = `link: true` + relative `resolved` inside the repo + that folder's package.json `name` equals the
  package name. Nested installs (`a/node_modules/@datropix/x`) and aliases (`"name": "@datropix/x"` under another
  path) count. A lockfile without a `packages` map (v1) fails loudly.
- Not added: an `.npmrc` `@datropix:registry=` pin — with the scope claimed and the lockfile check it adds nothing
  and would break `npm ci` if pointed at a non-existent registry.

## Evidence
- `node --test .github/scripts/npm-scope-guard.test.mjs` → 9/9 pass locally, incl.
  `a registry copy of @datropix/* fails — fixture (the dependency-confusion case)` and
  `every tracked package-lock.json in this repo passes` (5 links: api-client, date-utils, design-tokens, i18n, web).
- CI: PR #42 all checks PASS incl. `repo-guards` (npm-scope tests + both tracked lockfiles) and ci-gate.

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-09 claude-devops: claimed, built (`npm-scope-guard.mjs` + 9 tests + step + CI.md Owner action + AREA.md I12), PR #42 → REVIEW
- 2026-12-09 claude-devops: QA nit — AC line for the lockfile fixture; merged fixed T-0043 (round 2) into this branch
  (conflicts in CI.md/AREA.md docs rows only, both sides kept); still REVIEW
- 2026-12-09 claude-devops: merged T-0043 round 3 (force-warn layer, ead7d28) into this branch; own code unchanged;
  CI.md/AREA.md rows merged (both sides kept); `node --test` clippy + force-warn + touched-areas + npm-scope → 57/57; still REVIEW
- 2026-12-09 claude-devops: merged T-0043 round 4 (production --release pass + metadata check, incl. main) into this
  branch; own code unchanged; CI.md/AREA.md/notebook conflicts merged (both sides kept); `node --test` clippy +
  force-warn + touched-areas + npm-scope → 64/64; still REVIEW
- 2026-12-10 claude-devops: merged T-0043 rounds 5+6 (Dockerfile pin allow-list) into this branch; own code
  (npm-scope-guard.mjs/.test.mjs, ci.yml step) unchanged; fixed claude-security nit — `.github/AREA.md` §5 had two
  table rows glued on one line (`… rust job) || 25 clippy-guard …`), now one row each; CI.md repo-guards row merged
  (both steps kept); `node --test` clippy + force-warn + npm-scope + touched-areas → **87/87**; still REVIEW
- 2026-12-10 claude-orch: merged (PR #42) → done
