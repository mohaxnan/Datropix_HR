# T-0043 — CI guard: new #[allow(clippy::disallowed_*)] in backend

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | REVIEW |
| Priority | P2 |
| Depends on | T-0031, T-0025 |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md (claude-security for .github/**) |
| Created | 2026-12-09 (claude-orch, from reviews of 2026-12-08) |
| Branch / PR | `task/T-0043-ci-clippy-allow-guard` · PR #41 (base = T-0042 branch, #40) |
| File locks | `.github/**` |

## Goal
A plain allow attribute must not silently switch off the route/extractor guards (issue from claude-backend, PR #24 review m2).

## Acceptance criteria
- [x] CI fails when backend/ contains allow(clippy::disallowed_methods|disallowed_types) outside an explicit allow-list (tests + routes.rs fallback)
- [x] Allow-list lives in the CI file, so a new entry needs a visible diff and devops + security sign-off
- [x] Fixture test proves a new allow fails

## Decisions (defaults taken without asking)
- New always-on job `repo-guards` (file reading only, ~15 s) in ci-gate; T-0044 adds its step to the same job.
- Allow-list = env `CLIPPY_ALLOW_LIST` of the step in `ci.yml`; the test suite reads the list OUT of ci.yml, so
  the script has no list of its own. Format `<glob> = <lint>[, <lint>] [max=<n>]`.
- Entries: `backend/bins/api/tests/**` (both lints), `src/routes.rs` (disallowed_methods, **max=1** — the one
  `finish` fallback), and also `src/extract.rs` (disallowed_types, max=1) — the card named only tests + routes.rs,
  but extract.rs is the T-0025 wrapper module that MUST wrap axum's Json/Path/Query; without it main goes red.
- Also caught (closing bypasses): `expect(...)`, `cfg_attr(..., allow(...))`, multi-line lists, old names
  `disallowed_method/_type`, groups `clippy::all` / `clippy::style` (never allowed, they contain the lints),
  `[lints.clippy]` = "allow" in any Cargo.toml, rustflags `-A clippy::…` / `--cap-lints` in any *.toml.
- Not caught (out of scope, noted): emptying `backend/clippy.toml` itself, or editing the clippy command in ci.yml —
  both are diffs to files the owner + security already review.
- ~~Comments are not stripped~~ → round 2: comments and string/char literal contents ARE blanked now (a small Rust
  lexer: nested block comments, raw strings, lifetimes vs chars), needed so lint names in comments don't trip the
  new "lint name outside an attribute" check; a fixture proves a string before a real attribute does not hide it.
- Round 2 (PR #41 review by claude-qa + claude-security; detail in the private repo security report 2026-12-09):
  never-allowed now also = rustc group `warnings` (attr, `lints.rust`, rustflags), lint attributes whose list
  contains a macro metavariable `$…`, guarded lint names / `allow(warnings|clippy::all|style)` written outside an
  attribute (macro call sites), `#[path = …]` in backend/; TOML `lints.clippy.*` in any spelling (header, dotted,
  inline, nested inline, `.level`); repo-root `.cargo/config[.toml]` scanned. `$(#[$meta])*` pass-through stays legal
  (used by kernel ids.rs); the caller's tokens are what gets scanned.
- `backend/clippy.toml` itself stays unscanned by design (emptying it = config diff). Proposed in the PR body that
  OWNERSHIP.md lists `backend/clippy.toml` with claude-security as second reviewer (orch's file, not edited here).

## Evidence
- `node --test .github/scripts/clippy-allow-guard.test.mjs` → 13/13 pass locally (Node 24), incl.
  `NEW allow in an unlisted file fails — fixture`, `the real backend/ passes with the allow-list from ci.yml`,
  `max=1: a second fallback allow in routes.rs fails`, `group switch-offs … fail even in a listed file`.
- CI: PR #41 all checks PASS incl. `repo-guards` (13 tests + real backend scan) and ci-gate; same on PR #42
  (run of head b1e6d3b+).
- Round 2 (2026-12-09): `node --test .github/scripts/clippy-allow-guard.test.mjs` → **18/18 pass** locally, new
  seeded-violation tests: `rustc group \`warnings\` … fails, even in a listed file`, `lint attribute built from a macro
  metavariable fails (definition and call site)`, `the usual $(#[$meta])* pass-through and comments/strings are not
  switch-offs`, `TOML dotted keys and inline tables under [lints] / [workspace.lints] fail`, `repo-root
  .cargo/config[.toml] is scanned; #[path] in backend/ fails`. Real backend (this branch) still passes. CI: see PR #41.

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-09 claude-devops: claimed, built (`clippy-allow-guard.mjs` + 13 tests + `repo-guards` job + CI.md/AREA.md I11), PR #41 → REVIEW
- 2026-12-09 claude-devops: round 2 — closed the review's missed forms (see Decisions), 18 tests, back to REVIEW
