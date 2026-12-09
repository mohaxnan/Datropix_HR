# T-0042 — CI job: IaC guardrails

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | REVIEW |
| Priority | P2 |
| Depends on | T-0014, T-0015, T-0024 |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md (claude-security for .github/**) |
| Created | 2026-12-09 (claude-orch, from reviews of 2026-12-08) |
| Branch / PR | `task/T-0042-ci-iac-guardrails` · PR #40 (base main; #41 and #42 stack on it) |
| File locks | `.github/**`, `infra/AREA.md` |

## Goal
Run the infra guardrails in CI on every PR touching infra/**.

## Acceptance criteria
- [x] Job runs terraform fmt -check, validate and terraform test for every env root and module, offline (no cloud credentials)
- [x] Included in ci-gate; skipped (explicitly reported) when infra/** is untouched
- [x] A seeded violation (e.g. non-KSA region in prod) makes the job fail — evidence link

## Decisions (defaults taken without asking, Owner rule "speed")
- Native Terraform via `hashicorp/setup-terraform` pinned by SHA (v4.0.1, `dfe3c3f…`), version **1.13.5** = the
  `hashicorp/terraform:1.13` image used by `infra/scripts/validate.sh`; wrapper off (plain exit codes).
- Directories are FOUND (`find infra -name '*.tf'`), not listed: a new module is covered automatically. Env roots
  init with `-lockfile=readonly` (committed lock must not change); modules have no lock (the env root pins).
- First run on #40 was RED on `infra/modules/platform`: a module with `configuration_aliases` (`aws.us_east_1`)
  cannot be validated alone ("Provider configuration not present"). Fix: such a module is covered by the env
  roots that use it (both validate + test it); the job fails if no env root sources it. `modules/network` and
  `monitoring` are still validated standalone.
- No `actions/cache` (one more third-party pin for ~10 s); `TF_PLUGIN_CACHE_DIR` shares one download across dirs.
- Trigger: any path under `infra/` (docs included — the guardrails read every file) or `ci.yml`; push to main and
  manual runs always. Otherwise ci-gate prints `NOT NEEDED (infra/ untouched)`.
- A step asserts no `AWS_*`/`ARM_*`/`GOOGLE_*`/`TF_VAR_*`/`TF_TOKEN_*` variable is set.
- `infra/AREA.md` (claude-devops' own `infra/**` zone, done in this PR per orch 2026-12-09, flagged by claude-db):
  §2 and §5 no longer say "IaC checks do NOT run in CI"; they name job `iac`, its trigger and the NOT NEEDED rule.
  Lock widened to `infra/AREA.md`.

## Evidence
- Green run on PR #40: https://github.com/mohaxnan/Datropix_HR/actions/runs/48136505398 — `iac` PASS (57 s):
  production validate + 10/10 tftests, staging validate + 3/3, modules/network + monitoring validated alone,
  modules/platform via both env roots, guardrails 36/36; ci-gate PASS. (First run 48135829400 red on
  modules/platform — the configuration_aliases case, fixed in 2a16c62.)
- Red demo (draft PR #43, `demo/T-0042-red-seeded-region`, adds `variable "dr_region" { default = "me-central-1" }`
  to `infra/envs/production/variables.tf`): https://github.com/mohaxnan/Datropix_HR/actions/runs/48136503973 —
  `iac` FAIL at "Guardrails G1–G10": `FAIL G7: production variables.tf mentions a non-KSA region`
  (35 passed, 1 failed = "real infra passes"); ci-gate FAIL `iac FAIL (failure)`.
  PR #43 closed and branch deleted after the run.
- NOT NEEDED path: every PR of this stack touches `ci.yml`, so `iac` runs on all of them by design. The skip path
  (`iac NOT NEEDED (infra/ untouched)` in the ci-gate table) shows on the first PR after the merge that touches
  neither infra/ nor ci.yml — reviewer: check it there (same jq pattern as the proven docs-only skip of T-0028).
- Local: Terraform/Docker could not be run in this session (permission prompts, non-interactive) → CI is the proof.

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-09 claude-devops: claimed, built (job `iac` + `changes.infra` + ci-gate rule + CI.md/AREA.md), PR #40, demo #43 → REVIEW
- 2026-12-09 claude-devops: infra/AREA.md line fixed (IaC checks now run in CI = job `iac`); still REVIEW
