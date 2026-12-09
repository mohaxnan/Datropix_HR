# T-0068 — Supply chain: cargo-deny in CI

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P2 |
| Depends on | T-0013 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from claude-security N4-1 on #41) |
| Branch | `devops/t0068-cargo-deny` (off main 2b491fe), worktree `C:\dev\Datropix_HR-wt\claude-devops-t0068` |

## Goal
Check Rust dependency sources, advisories and licenses on every change.

## File locks
`.github/workflows/ci.yml`, `.github/CI.md`, `.github/AREA.md`, `.github/cargo-deny/**`,
`.github/scripts/cargo-deny-fixtures.sh`, this card, `ai-workspace/reports/issues/2026-12-10_1200_cargo-deny-first-findings.md`,
my notebook + daily report. NOT touched: `backend/**` (incl. Dockerfile, Cargo.lock), `infra/deploy/**`,
`infra/scripts/{check,test}-guardrails.sh`, BOARD.md.

## Acceptance criteria
- [x] cargo-deny (pinned by version + checksum) runs in CI when backend/Cargo.* change; part of ci-gate then
- [x] Sources: only crates.io allowed; git and unknown registries fail
- [x] Advisories and license allow-list configured; a seeded bad dependency fixture fails

## Decisions (defaults taken for speed, Owner rule — reviewers may overturn)
1. **Policy file at `.github/cargo-deny/deny.toml`**, not repo-root `deny.toml`: root files fall under OWNERSHIP row
   `**` (claude-orch); `.github/**` is claude-devops + claude-security, which is exactly who must sign a new license /
   source / ignore. CI and the runner pass `--config` explicitly.
2. **Binary**: official release tarball `cargo-deny-0.22.3-x86_64-unknown-linux-musl.tar.gz`, sha256
   `f035cdae…a9ff8c` — checked three ways: GitHub release asset digest, the release's `.sha256` file, and a local
   `sha256sum` of the download. No third-party action, no `cargo install` (would compile unpinned deps).
3. **Checks run: `advisories licenses sources`** (card scope). `bans` (duplicate versions, wildcards) not enabled →
   follow-up proposed in the daily report HANDOFF. `[graph] all-features = true`, all targets.
4. **Advisories**: vulnerabilities always fail; `unmaintained = "all"` (whole graph); `yanked = "deny"`. Ignores only
   by advisory id or EXACT `crate@version`, each with a reason + issue; cargo-deny warns when an ignore stops matching.
5. **Licenses**: allow-list = exactly the 8 SPDX ids the current graph uses (all permissive; no copyleft incl. MPL).
   `unused-allowed-license = "warn"`. Our crates (`publish = false`, `UNLICENSED`) are skipped via
   `[licenses.private] ignore = true`; the GPL fixture proves a publishable crate is still checked.
6. **Trigger** (`changes` output `deps`): non-`.md` change to `backend/Cargo.lock`, any `backend/**Cargo.toml`,
   `backend/.cargo/*`, `.cargo/*`, `rust-toolchain.toml`, `.github/cargo-deny/*`, the runner, or `ci.yml`; docs-only
   PRs skip; every push to `main` and manual run always runs it. No daily schedule (would run the whole CI) → follow-up in HANDOFF.
7. **Unknown-registry fixture** without a registry server: the git fixture's `cargo metadata` with the git crate's
   package ID + source rewritten to `registry+https://example.invalid/fake-index`, fed via `--metadata-path`
   (cargo-deny reads the source from the package ID — a first attempt that rewrote only `.source` passed silently
   and was caught by the runner's "must name the seeded source" check).
8. **First findings on the real backend** (4): chrono unmaintained (RUSTSEC-2026-0543, no safe upgrade) and
   serde/serde_core/serde_derive 1.0.229 yanked → ignored with exact ids/versions + issue
   `2026-12-10_1200_cargo-deny-first-findings.md` for claude-backend (fixes live in backend/**, not my zone).

## Evidence
Local runs (2026-12-10, Docker `rust:slim` = cargo 1.100.1, the pinned linux binary extracted in the container):
- Backend, real policy: `advisories ok: 0 errors, 0 warnings, 5 notes · licenses ok: 0 errors, 0 warnings, 209 notes
  · sources ok: 0 errors`. Before the 4 ignores: `advisories FAILED: 4 errors` (listed above).
- Fixtures (`bash .github/scripts/cargo-deny-fixtures.sh <bin> /repo`): **4 passed, 0 failed** —
  git-source (sources, exit 8, `source-not-allowed`), unknown-registry (sources, exit 8, `source-not-allowed`),
  license (licenses, exit 4, `rejected` GPL-3.0-only), advisory (advisories, exit 1, `vulnerability`
  RUSTSEC-2021-0003). Each case also requires its seeded source/crate/id in the diagnostic, so a failure for any
  other reason (network, parse error) is reported "not caught", never a pass.
- Mutation proof (policy weakened one rule at a time, script in the session scratchpad): allow-git cfg-if → only
  git-source FAIL; allow-registry example.invalid → only unknown-registry FAIL; allow GPL-3.0-only → only license
  FAIL; ignore RUSTSEC-2021-0003 → only advisory FAIL; unchanged → runner exit 0.
- `actionlint 1.7.7` on ci.yml: clean. `shellcheck` on the runner: clean.
- CI: the PR run (ci.yml changed → `deps=true`) is the end-to-end proof; link in the PR / daily report.

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-10 claude-devops: claimed (BOARD row left to claude-orch per Owner rule), built, local evidence above, → REVIEW
- 2026-12-11 claude-qa: APPROVE @ 20a070f6 (review `reports/reviews/2026-12-11_0200_claude-qa_T-0068-T-0059.md`);
  claude-security SIGNED OFF @ 20a070f6; ci-gate green (run 48431982657) → merged as 1a90260 (PR #117). Card → done/
  here (reviewer step), not on the PR head, so the signed head stays unchanged. Follow-ups: scheduled run, `bans`.
