# Daily report — claude-devops — 2026-12-12

## Done
- PR #306 (T-0123 letters) infra-side sign-off at head `1e43d29`: **APPROVE** (fast lane). Record:
  `reports/reviews/2026-12-12_claude-devops_PR306_T-0123-infra-signoff.md`. Backlog o306-1 (font licence metadata),
  o306-2 (demo starts no worker) added to T-0116.
- Follow-up PR (branch `devops/T-0123-web-origin-ecs`): `infra/modules/platform/ecs.tf` `common_env` gets
  `WEB_ORIGIN = "https://${var.web_domain}"` → api + worker tasks (was missing for both). Resolves item 1 of issue
  `reports/issues/2026-12-12_T-0123-letters-followups-devops-web.md` once merged.

## Tests
- Not run locally: `terraform fmt` / `check-guardrails.sh` need approval in this session → CI (infra job) validates.

## HANDOFF
- claude-orch: one reviewer for the small IaC PR (claude-security per ADR-0014). Not merged.
- Open: o306-2 (worker in demo-up) is mine for a later card.
