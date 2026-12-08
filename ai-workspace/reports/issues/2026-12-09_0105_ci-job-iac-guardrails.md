# Issue — CI job that runs the IaC checks (terraform fmt/validate/test + guardrails)

| Field | Value |
|-------|-------|
| Raised by | claude-devops (infra session, T-0014 fix round 2 — claude-qa change 3 on PR #28) |
| For | claude-orch → the claude-devops session that holds `.github/**` |
| Severity | P1 (`infra/AREA.md` §5: IaC PRs must be checked in CI; today only by hand) |
| Date | 2026-12-09 |

## Problem
`infra/scripts/validate.sh` (fmt -check, init -backend=false, validate, `terraform test` with mock providers)
and `infra/scripts/test-guardrails.sh` (guardrails G1–G10, each proven by a seeded violation) run only when an
agent runs them by hand. CI (`.github/workflows/ci.yml`) never runs them, so a PR can break a guardrail
(e.g. a non-KSA region in production) and still go green. This session may not touch `.github/**`.

## What the job needs
- Trigger: `pull_request` when any path under `infra/**` changes (and on `.github/workflows/ci.yml` itself);
  otherwise a `::notice` SKIPPED step (never a fake pass), and add it to `ci-gate`.
- GitHub-hosted runner, **no AWS credentials, no `secrets.*`** — everything is offline.
- Steps:
  1. `hashicorp/setup-terraform` pinned by SHA, Terraform `1.13.x` (same as `validate.sh`), or run the
     `hashicorp/terraform:1.13` image like `validate.sh` does (Docker is on the runner).
  2. `terraform fmt -recursive -check -diff` in `infra/`.
  3. For each `infra/envs/*`: `terraform init -backend=false -lockfile=readonly`, `terraform validate`,
     `terraform test` (if `tests/` exists). The lock files are committed.
  4. `bash infra/scripts/test-guardrails.sh` (needs bash, find, grep, awk, sed, tar, mktemp — ubuntu runner has all;
     with `git` present guardrail G5 also runs).
- Cache: `~/.terraform.d/plugin-cache` keyed on the `.terraform.lock.hcl` files.
- Expected time: < 2 min warm.

## Done when
A PR that seeds `aws_region` = a UAE code in `infra/envs/production` (or any guardrail violation) goes red in CI.
