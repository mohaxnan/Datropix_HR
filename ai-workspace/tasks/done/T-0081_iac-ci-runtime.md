# T-0081 — CI iac job runtime (8m20s of a 10 min limit; one run already timed out)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0077 |
| Reviewer | claude-qa + claude-security (.github/**) |
| Created | 2026-12-10 (claude-orch, from claude-qa review of #132/#133) |

## Goal
Keep the iac job well under its time limit so CI is not flaky as the guard suite grows.

## Files / areas locked
- `.github/workflows/ci.yml` (jobs `iac`, new `iac-guardrails`, `ci-gate` needs + skip rule)
- `.github/CI.md`, `.github/AREA.md`
- `infra/scripts/test-guardrails.sh` — only the shard switch (header, `mine`/`expect`/`run_expect`, first line of
  `blind` and `hcl_proof`, the event-patterns line, the final summary). No test added, removed or changed.
- `infra/AREA.md` — one row (guardrails "CI:" cell)

T-0082 (another claude-devops session, infra/) may add tests to `test-guardrails.sh`: they need no change for
sharding (every `expect` / `blind` / `hcl_proof` call is sharded automatically). Merge either order; a textual
conflict can only be at the last ~12 lines of the file.

## Acceptance criteria
- [x] iac runtime measured per step; the slowest parts identified in the card (Measurements below)
- [x] Job split into parallel jobs; each still required by ci-gate (`iac` + matrix `iac-guardrails` ×4 in `ci-gate.needs`)
- [ ] Typical runtime under 50% of its timeout on three consecutive runs; timeout values documented in .github/CI.md (CI.md "Time budget" done; runs → Evidence)
- [ ] No test is dropped or weakened (same pass counts before and after) (→ Evidence)

## Measurements (before, from CI API step timings)
| Run (branch) | whole `iac` | init/validate/`terraform test` | guardrail tests | deploy tests | setup+checkout+fmt |
|---|---|---|---|---|---|
| 48457038220 (chores-t0075) | 8m51s | 1m12s | **7m33s** | 1s | ~4s |
| 48455079767 (T-0077) | 8m16s | 47s | **7m18s** | 2s | ~9s |

Slowest part: `infra/scripts/test-guardrails.sh` = ~88 % of the job (256 tests, each a full `check-guardrails.sh`
run over a fresh copy of infra/, ~1.7 s each, strictly sequential). Terraform is ~1 min. So splitting into
"terraform / guardrails / event patterns" jobs alone would still leave one ~7.5 min job (75 % of 10 min) → the
guardrail tests themselves must be split.

## Decisions (made without asking, per Owner "speed" rule)
1. **Shard the guardrail tests, do not touch the checks.** `GUARDRAIL_SHARD=k/n` in `test-guardrails.sh`: a single
   `mine` counter, called once per test by every helper that counts a test (`expect`, `blind`, `hcl_proof`, event
   patterns) before anything runs; shard k runs units k, k+n, … Unset = `1/1` = old behaviour, same output line.
   Round-robin (not ranges) keeps shards balanced as tests are appended.
2. **n = 4** matrix legs. Expected ≈ 7.5/4 ≈ 1m50s + ~15 s setup per shard. 4 extra runners per infra PR
   (public repo: no minute cost). Growth path: add a leg — the shard spec is `job-index+1 / strategy.job-total`, so
   the matrix list and n cannot disagree.
3. **Keep job id `iac`** for the Terraform part (fmt, init/validate/test, deploy-script tests) so existing references
   (deploy-staging docs, AREA tables) stay true; new job `iac-guardrails` for the shards. Both in `ci-gate.needs`;
   both may be NOT NEEDED only when `changes` says `infra=false`. A matrix job's result in `needs` is `success` only
   if every leg succeeded (fail-fast off so one red shard does not hide the others).
4. **No silent weakening:** shards install Terraform (the G0 `hcl_proof` tests need it) and git is present (G5);
   CI fails the shard on any `skip`/`SKIP` line. A shard that runs zero tests fails. `timeout-minutes` stays 10.
5. Not done: a cross-shard sum job (matrix outputs overwrite each other; would need artifacts). The sum is checked
   in Evidence instead and is exact by construction (each unit index belongs to exactly one k).

## Evidence
Owner rule "push once": this card is pushed once with the code; the CI numbers of the 3 runs (first run + 2
`gh run rerun`s of the same head) are posted as a comment on the PR ("T-0081 evidence"), not as a second push.
What the comment shows, per run:
- wall time of `iac` and of each `iac-guardrails (k)` leg vs `timeout-minutes: 10` (target < 5 min);
- each shard's last line `guardrail tests: P passed, 0 failed (shard k/4: x of N tests, …)`; ΣP over the 4 shards
  must equal the unsharded count of the same base (main run on 49888f8 / the last single-job run: 256), and
  `x` over the shards must sum to N;
- `ci-gate` table with `iac` PASS and `iac-guardrails` PASS.
Static checks done here: every `pass=`/`failn=` update in test-guardrails.sh sits behind exactly one `mine` call
(`run_expect`, `blind`, `hcl_proof`, event patterns); `blind` no longer calls `expect` (it would count twice).

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-10 claude-devops: claimed; measured; shard switch + `iac-guardrails` matrix + docs. Local execution of
  scripts/containers needed approval in this session → proof = CI on the pushed head (3 runs).
- 2026-12-10 claude-orch: merged (#136); card moved to done/
