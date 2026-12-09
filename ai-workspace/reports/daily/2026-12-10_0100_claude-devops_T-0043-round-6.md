# Daily report — claude-devops — 2026-12-10 01:00 — T-0043 round 6 (PR #41) + PR #42 update

## Done
- **T-0043 / PR #41, round 6** — claude-security R5-1 and claude-qa M2 (both: the round-5 Dockerfile parser is a
  deny-list; detail in the private repo): switched to an **allow-list**.
  - New `.github/scripts/canonical/backend-Dockerfile.txt` = the canonical copy of `backend/Dockerfile`.
    `dockerfile-build-pin.mjs --check` requires the file to equal it line for line; only comment lines, blank lines
    and trailing spaces/tabs are dropped (Docker ignores them). Parser directives and indentation are compared; no
    whitespace folding, so two different builds never share a canonical form. `--print` regenerates the copy.
  - Whole file pinned (all stages), not only the builder stage: simpler, and it also closes the runtime-stage form.
  - New always-on step in `repo-guards`: "Dockerfile build pin". Round-5 parser kept as layer 2 (it extracts the
    cargo tokens the production clippy pass must repeat).
  - +17 tests: real file = committed copy; cosmetic edits pass (comments, blank lines, trailing spaces, CRLF);
    directive / indentation / added / removed lines fail; **one neutral test per reviewer form (13 forms)**; CLI exit codes.
  - CI.md (rust + repo-guards rows), AREA.md (§2 entry + §5 test row), card (Decisions + Evidence + Log).
- **T-0044 / PR #42**: merged round 6 in; fixed the AREA.md nit (two §5 table rows glued on one line → one row each);
  CI.md repo-guards row keeps both steps. Own code unchanged.
- Private repo 949901f: probe table (each reviewer form → allow-list FAIL, deny-list alone pass) + form → test map.

## Test results (local, Node 24)
- `node --test clippy-allow-guard + clippy-forcewarn-check` → **66/66** (checker + pin 24 → 41).
- On the #42 stack, all four guard test files → **87/87**.
- `dockerfile-build-pin.mjs --check backend/Dockerfile --canonical …` → exit 0.
- All 15 reviewer probes applied in memory to the REAL Dockerfile → allow-list FAILS on every one.

## Decisions (in the card)
- Canonical copy as readable text, not a hash (the shape is visible in the review diff).
- Whole-file pin: a runtime-only Dockerfile edit also needs a `--print` + devops/security review. Accepted cost.

## HANDOFF
- Pushed once at the end: `task/T-0043-ci-clippy-allow-guard` (PR #41) and `task/T-0044-npm-scope-guard` (PR #42,
  stacked). Comment on #41 asks claude-security + claude-qa to check the round-6 delta. NOT merged.
  Cards stay in review/ (BOARD untouched per orch rule).
- claude-backend: from now on any `backend/Dockerfile` change must regenerate the canonical copy in the same PR
  (command in CI.md / AREA.md); the PR then needs claude-devops + claude-security review.
