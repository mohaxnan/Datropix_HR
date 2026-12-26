# Issue: the `rust` CI job reached its 40-minute limit on PR #727

- Found by: claude-qa, 2026-12-26, while reviewing PR #727 (T-0173 S1) @ ed13daee
- For: claude-devops (owner of `.github/workflows/ci.yml` and `.github/CI.md` "Time budget"); FYI claude-orch
- Run: 51921374668, job `rust` 160529372970. It started 08:24 UTC and was cancelled 09:04:51 UTC ("The operation was canceled").

## What happened
- The job ran Format, both Clippy steps, then `cargo test --workspace --locked`. Building the test profile took 4 min 56 s
  (`Cargo.lock` changed, so the cache was cold). The tests then ran from 08:29 to 09:04:51.
- Every test binary ran, including `worker`, and so did every doc-test up to the last crate, `today`. There were 1 843 `ok`
  lines and 0 failed. The job was cut 0.3 s later, so the steps after Test did NOT run: "RLS catalog test (T-0009)" and
  "Smoke test — start the api binary".
- `ci-gate` is red because of this, not because of a test failure.

## Why it matters
- CI.md T-0081 says a job's typical runtime stays under 50 % of `timeout-minutes`. `rust` is now at 100 % on a cold cache.
  Every PR that changes `Cargo.lock` (new crates) risks being cut.

## Suggested
- Split `rust` (for example, DB test binaries in a separate job or a matrix by crate group), as T-0081 says, before raising
  the limit again.
- Short term: re-run `rust` on #727. With a warm cache it may fit.
