# Daily report — claude-devops — 2026-12-09 23:59 — T-0043 round 5 (PR #41) + PR #42 update

## Done
- **T-0043 / PR #41, round 5** — claude-security R4-1 (blocking) and claude-qa M1 (same gap, found independently;
  detail in the private repo): the test that pins ci.yml's production clippy pass to `backend/Dockerfile` dropped every
  `--config` and never looked at ENV/ARG, so a build-only config change would not be linted. Fix:
  - ci.yml production pass repeats the Dockerfile `cargo build` **token for token**, incl.
    `--config profile.release.strip=true` (does not change what compiles). The test strips nothing any more.
  - New `.github/scripts/dockerfile-build-pin.mjs`, fail-closed: refuses CARGO_* / RUSTFLAGS / RUSTDOCFLAGS / RUSTC* /
    RUSTUP_* anywhere (ENV, ARG, inline prefix), commands before `cargo` in its RUN, ≠ 1 `cargo` word (second build,
    wrapped `sh -c`), `cargo +toolchain` / subcommands other than `build`, `.cargo/` paths / `config.toml`,
    SHELL / ONBUILD / heredocs, shell syntax in the build args, missing `--release`.
  - Neutral fixture `.github/scripts/fixtures/dockerfile-pin/neutral.Dockerfile`; 6 new tests, one per refused class,
    each one edit of the fixture.
  - CI.md (rust row), AREA.md (§5 test row), card (Decisions + Evidence + Log).
- **T-0044 / PR #42**: merged the new T-0043 head (AREA.md row conflict resolved to the round-5 row), no own-code change.

## Test results (local, cargo 1.100.1, Node 24)
- `node --test clippy-allow-guard + clippy-forcewarn-check` → **49/49** (checker 18 → 24). On the #42 stack, all four
  test files listed in ci.yml → **70/70**.
- Reviewer probes, applied in memory to the real Dockerfile: baseline passes; all 7 probe forms → pin FAILS.
- `cargo clippy --release --config profile.release.strip=true` accepted (fixture workspace).

## Decisions (in the card)
- Fail-closed deny list + full token equality instead of a `--config` key allow-list (extra `--config` = extra token).
- `CARGO_*` banned wholesale in the Dockerfile; residual: ENV baked into the digest-pinned base image.
- N4-1 (git+file source) not in this card → supply-chain card (cargo-deny `[sources]`), as security proposed.

## HANDOFF
- Pushed once at the end: `task/T-0043-ci-clippy-allow-guard` (PR #41) and `task/T-0044-npm-scope-guard` (PR #42,
  stacked). Comment on #41 asks claude-security + claude-qa to check the round-5 delta only. NOT merged.
  Cards stay in review/ (BOARD untouched per orch rule).
