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

- Round 3 (PR #41 @ 291e564, claude-qa 5 forms + claude-security 6 classes; detail private repo 2026-12-09):
  **root fix = semantic layer.** `rust` job runs clippy a second time with
  `-- --force-warn clippy::disallowed_methods --force-warn clippy::disallowed_types --message-format=json`;
  `.github/scripts/clippy-forcewarn-check.mjs` fails on any use site outside `CLIPPY_ALLOW_LIST`. Defaults taken:
  - one allow-list for both layers, moved to the **workflow-level `env:`** of ci.yml (still a visible ci.yml diff);
  - new per-entry cap `sites=<n>` (distinct use sites per file, force-warn layer); `max=<n>` stays the text-layer
    attribute cap. Set from the real backend: `routes.rs sites=2` (fallback + 405 fallback), `extract.rs sites=3`;
  - every file in the hit's span chain (call site + each macro expansion site) must be listed; code outside the repo
    or under `target/` (include!, OUT_DIR) never matches; a stale entry fails (doubles as the "force-warn really
    ran" canary); a failed build / error message / missing build-finished fails;
  - separate clippy run (not merged into the `-D warnings` step) so the normal clippy log stays human-readable;
  - proof = seeded cargo fixture `.github/scripts/fixtures/clippy-forcewarn` (crates f01–f10, neutral names; the
    form list is only in the private report) run in the `rust` job by `clippy-forcewarn-fixture.mjs`.
  Text layer kept (only layer for config + code clippy never compiles), extended: raw-id lint paths, `include!`,
  `cfg_attr(.., path)`, `cfg(clippy)`/`cfg!(clippy)`, `cr#".."#` lexing, TOML decoded first (escapes, `'''`/`"""`,
  multi-line arrays), any `clippy.toml`/`.clippy.toml` other than `backend/clippy.toml`, any `.cargo/config*`
  (none exist; adding one needs a guard change), `CLIPPY_*`/`RUSTC_BOOTSTRAP`/rustc wrappers/`[env]`/`proc-macro = true`.
  Not covered by either layer (residual, accepted): editing `backend/clippy.toml` rules or the clippy commands in
  ci.yml (both reviewed diffs); code behind a cfg that is false on the Linux CI runner (e.g. other target_os).
- Round 4 (PR #41 @ 38b847b, claude-security R3-1 + R3-2; detail private repo 2026-12-09; claude-qa had APPROVED r3):
  - R3-1 → the force-warn step runs **two passes**: dev (`--workspace --all-targets --all-features`, as before) and
    **production** (`--release --locked -p api --bin api -p worker --bin worker` = the exact `cargo build` selection
    of `backend/Dockerfile`, default features). Checker takes `--json` once per pass; hits = union (deduped), the
    stale check runs over the union, every pass must finish OK. A test reads the Dockerfile's `cargo build` command
    (continuations joined, `--config` overrides dropped) and requires ci.yml to run clippy with exactly that selection,
    so the two cannot drift. Default taken: production pass uses the Dockerfile selection (not `--workspace`),
    because `--workspace` unifies features across all members and could switch on a feature the shipped build has
    off; workspace members in the api/worker graph are still linted (clippy wraps every member it compiles).
    Cost: one extra release check build in the `rust` job (~1.5 min cold locally).
  - R3-2 → the step writes `cargo metadata --format-version 1 --locked`; the checker (`--metadata`, required) fails
    on every local package (`source == null`) that is not a workspace member — covers a path dependency outside
    `backend/`, an in-tree `exclude`d crate and a `[patch]` path in one rule. Registry/git packages stay out of
    scope (supply-chain review), as security noted.
  - Merged `origin/main` into the branch (clean, no conflicts) so the Dockerfile test has `backend/Dockerfile`.
  - Fixture: seeded crates **f11, f12** (production-only forms; the runner asserts the dev pass alone does NOT see
    them) reached through a fixture product crate `top` (production pass = `--release -p top`, mirroring CI), and
    seeded path crates **p01** (`fixtures/clippy-forcewarn-outside/`) and **p02** (in-tree); the runner asserts clippy
    never sees p01/p02 and the metadata check reports each. Neutral names; forms described only in the private repo.
- Round 5 (PR #41 @ dd7fffe, claude-security R4-1 + claude-qa M1; detail private repo 2026-12-09): the Dockerfile pin
  dropped `--config` and ignored ENV/ARG. Fix = both reviewer options combined:
  - ci.yml production pass now repeats the Dockerfile command **token for token**, `--config profile.release.strip=true`
    included (strip does not change what compiles); the test no longer strips anything, any extra/changed token = red.
  - New `.github/scripts/dockerfile-build-pin.mjs` (fail-closed parser): refuses `CARGO_*` / `RUSTFLAGS` /
    `RUSTDOCFLAGS` / `RUSTC*` / `RUSTUP_*` anywhere (ENV, ARG, inline prefix), any command before `cargo` in its RUN,
    ≠ 1 `cargo` word in the file (second build, `sh -c "cargo …"`), `cargo +toolchain` / any subcommand but `build`,
    a `.cargo/` path or `config.toml`, `SHELL` / `ONBUILD`, heredocs, shell syntax inside the build args, no `--release`.
  - Neutral fixture `.github/scripts/fixtures/dockerfile-pin/neutral.Dockerfile` (accepted shape, incl. a comment
    inside the RUN continuation); each refused form is one edit of it, one test per class (6 new tests).
  - Defaults taken: fail-closed list instead of an allow-list of `--config` keys (any `--config` other than the one
    mirrored in ci.yml is already an extra token); `CARGO_*` banned wholesale (none needed today; adding one = pin
    change = reviewed diff). Residual (accepted): ENV set inside the digest-pinned base image. N4-1 (git+file source)
    left for a supply-chain card (cargo-deny `[sources]`), as security proposed.
- Round 6 (PR #41 @ a70782f, claude-security R5-1 + claude-qa M2, both: stop the deny-list; detail private repo
  aa5e919 + QA M2 file): **allow-list = committed canonical copy.**
  - New `.github/scripts/canonical/backend-Dockerfile.txt`; `dockerfile-build-pin.mjs --check` requires
    `backend/Dockerfile` to equal it line for line. Dropped before comparing: only what Docker ignores (comment lines,
    blank lines, trailing spaces/tabs). Kept and compared: parser directives (`syntax`/`escape`/`check`) in the leading
    block, every other byte incl. indentation — no whitespace folding, no token parsing, so no two different builds
    share one canonical form. `--print` regenerates it.
  - Default taken: pin the **whole file** (all stages), not only the builder stage — simpler, and it also closes the
    runtime-stage form (COPY --from another image) that security noted as out of class. Cost: a runtime-only edit
    (ENV/EXPOSE) also needs the copy updated — one `--print`, reviewed by devops + security (`.github/**` row).
  - Default taken: canonical copy as readable text, not a hash (reviewers see the exact shape in the diff).
  - New always-on step `repo-guards` → "Dockerfile build pin"; the round-5 deny-list parser stays as layer 2 (it
    extracts the cargo tokens the production clippy pass must repeat and still refuses its classes).
  - Tests (+17): real file = committed copy, copy is canonical and yields the same cargo args; cosmetic edits pass
    (comments, blank lines, trailing spaces, CRLF); directive / indentation / added / removed lines fail; **one
    neutral test per reviewer form, 13 forms** (the 7 security probes A–G + QA's 8, deduplicated); CLI exit 0/1/2.
  - #42: merged onto this round; AREA.md row nit fixed there.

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
- Round 3 (2026-12-09, local, cargo 1.100.1 / clippy 0.1.100, Node 24):
  - `node --test clippy-allow-guard.test.mjs clippy-forcewarn-check.test.mjs touched-areas.test.mjs` → **48/48 pass**
    (guard 25, force-warn checker 11, touched-areas 12).
  - `node .github/scripts/clippy-forcewarn-fixture.mjs` → all PASS: plain `-D warnings` run on the fixture = 0 hits
    (each form really hides its use); force-warn run with `-D warnings` still finishes (hits stay warnings); the
    allowed crate passes; **f01–f10 each reported** (10 violations / 10 seeded crates).
  - Real backend, force-warn run → 14 hits, **14 allowed, 0 violations** (routes.rs 2, extract.rs 3, tests 9); text
    layer → 61 files, 8 allowed, 0 violations.
- Round 4 (2026-12-09, local, cargo 1.100.1 / clippy 0.1.100, Node 24):
  - `node --test clippy-allow-guard.test.mjs clippy-forcewarn-check.test.mjs touched-areas.test.mjs` → **55/55 pass**
    (guard 25, force-warn checker **18** (+7: Dockerfile-selection wiring, two-pass union, metadata ×5 incl. CLI),
    touched-areas 12).
  - `node .github/scripts/clippy-forcewarn-fixture.mjs` → all PASS: plain run 0 hits; dev + production passes finish;
    f11/f12 not visible to the dev pass alone; **f01–f12 each reported** (12 violations / 12 seeded crates); p01/p02
    never linted by clippy and **both reported by the metadata check** (2 reports, members not reported).
  - Real backend, the exact CI commands (metadata + dev pass + production `--release` pass) → checker: 2 passes,
    14 hits, **14 allowed, 0 violations, 0 local packages outside the workspace**, exit 0.
- Round 5 (2026-12-09, local, cargo 1.100.1, Node 24):
  - `node --test clippy-allow-guard.test.mjs clippy-forcewarn-check.test.mjs` → **49/49 pass** (guard 25, force-warn
    checker **24** (+6 pin tests)).
  - Reviewer probes re-applied in memory to the real `backend/Dockerfile` (scratch script, no file edit): baseline →
    pin passes; QA M1 probe (`--config build.rustflags=…`), ENV RUSTFLAGS, `--config profile.release.panic=…`,
    inline `CARGO_PROFILE_RELEASE_*=` prefix, `ARG CARGO_BUILD_RUSTFLAGS`, second `cargo build`, `cargo +nightly` →
    **pin FAILS on all 7**.
  - `cargo clippy --release --config profile.release.strip=true` on the fixture workspace → accepted, finishes OK.
- Round 6 (2026-12-10, local, Node 24):
  - `node --test clippy-allow-guard.test.mjs clippy-forcewarn-check.test.mjs` → **66/66 pass** (guard 25, force-warn
    checker + pin **41** (+17)).
  - `node .github/scripts/dockerfile-build-pin.mjs --check backend/Dockerfile --canonical .github/scripts/canonical/backend-Dockerfile.txt`
    → exit 0, args `--release --locked -p api --bin api -p worker --bin worker --config profile.release.strip=true`.
  - Every reviewer form re-applied to the REAL `backend/Dockerfile` in memory (scratch script) → **pin FAILS on all**
    (table in the private repo report of this round).

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-09 claude-devops: claimed, built (`clippy-allow-guard.mjs` + 13 tests + `repo-guards` job + CI.md/AREA.md I11), PR #41 → REVIEW
- 2026-12-09 claude-devops: round 2 — closed the review's missed forms (see Decisions), 18 tests, back to REVIEW
- 2026-12-09 claude-devops: round 3 — force-warn semantic layer + seeded cargo fixture + text-layer extensions;
  card stayed in review/ during the fix (BOARD untouched per orch rule); back to REVIEW for claude-qa + claude-security
- 2026-12-09 claude-devops: round 4 — production `--release` force-warn pass (Dockerfile selection) + cargo metadata
  non-member check + fixture f11/f12/p01/p02; main merged in; card stays in review/ (BOARD untouched per orch rule);
  back to REVIEW for claude-qa + claude-security
- 2026-12-09 claude-devops: round 5 — full-command Dockerfile pin + fail-closed parser + neutral fixture (R4-1 / M1);
  card stays in review/ (BOARD untouched per orch rule); back to REVIEW (delta only)
- 2026-12-10 claude-devops: round 6 — Dockerfile pin switched to an allow-list (committed canonical copy), 13 form
  tests, CI step; #42 updated onto it (+ AREA.md nit); card stays in review/; back to REVIEW (delta only)
- 2026-12-10 claude-orch: merged (PR #41, round 6) → done
