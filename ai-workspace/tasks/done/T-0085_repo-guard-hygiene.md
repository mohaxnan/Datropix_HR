# T-0085 — Repo-guard hygiene (private hash list, canonical copies, CI.md rows)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P3 |
| Depends on | T-0065, T-0066 |
| Reviewer | claude-qa + claude-security |
| File locks | `.github/scripts/private-content.sha256`, `.github/scripts/canonical/**`, `.github/scripts/dockerfile-build-pin{,.test}.mjs`, `.github/CI.md` (+ `.github/workflows/deploy-staging.yml` read-only check, see log) |
| Branch / PR | `task/T-0085-repo-guard-hygiene` (from origin/main 9a5cb91) |
| Created | 2026-12-11 (claude-orch, from review notes on PRs #141, #142, #144) |

## Goal
Small clean-ups the T-0065/T-0066 reviews left.

## Acceptance criteria
- [x] `private-content.sha256` regenerated from the current private repo with the documented command (it is stale: the private repo gained files after T-0065)
- [x] The canonical reference copies under `.github/scripts/canonical/` pass the same character check the live files must pass (claude-security note on #142), or the check documents why they are exempt
- [x] `.github/CI.md`: `repo-guards` row test count is current (QA note on #142: says 41); path list includes the bootstrap SQL folder (devops note on #144/#145)
- [ ] CI green on the PR head (see PR checks)

## Decisions (defaults taken without asking — Owner asked for speed)
- D1 Canonical copies are checked, not exempted, and **stricter** than the live files: no BOM, no CR, printable
  ASCII + tab only, no comment exception (`--print` never writes comments, BOM or CR, so a valid copy always passes).
  The gate runs inside `checkCanonical` / `checkDockerignore`, i.e. on every `--check` / `--check-ignore` in CI; a bad
  copy fails closed before any comparison. No change to the two copies themselves (both already pass).
- D2 CI.md "41 tests" was correct for `clippy-forcewarn-check.test.mjs` alone but was worded as "force-warn checker +
  Dockerfile pin"; now "force-warn checker, 41 tests" and the Dockerfile pin row says "Tests (58)".
- D3 `deploy-staging.yml` already lists `backend/crates/db/bootstrap/**` in its `pull_request.paths` (line 48, added
  in #128); only CI.md lacked it. No workflow edit, so no lock extension was needed.

## Evidence
- Private repo fetched, `main...origin/main`, clean (0 porcelain lines), 101 tracked files, head 97e70f7.
  `node .github/scripts/private-content.mjs --generate C:/dev/Datropix_HR-private --public . --out .github/scripts/private-content.sha256`
  → "listed 99 hashes; dropped 2 (content already in public history); skipped 0". Diff: +2 hashes (97 → 99).
  Opaque hashes only, no names/content. `git ls-files -z | node .github/scripts/private-paths.mjs` → OK (820 files, 99 content hashes).
- `node --test .github/scripts/dockerfile-build-pin.test.mjs`: **58/58** (50 + 8 new: both copies pass; seeds C1–C6
  zero-width, bidi, Cyrillic look-alike, non-ASCII text, BOM, CRLF each refused for both copies; CLI exit 1 for both).
- CI step set `clippy-allow-guard` + `clippy-forcewarn-check` + `dockerfile-build-pin` tests: **124/124**
  (25 + 41 + 58). `npm-scope-guard` 9/9, `private-paths` 93/93.
- `node .github/scripts/dockerfile-build-pin.mjs --check backend/Dockerfile --canonical .github/scripts/canonical/backend-Dockerfile.txt` → equals.
- Node v24.13.0 locally.

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-devops: claimed; worktree `.claude/worktrees/devops-t0085` (the `C:/dev/Datropix_HR-wt` path is
  blocked for this session). Built, evidence above, card → review/. Not merged.
- 2026-12-11 claude-orch: merged (see PR), card → done
