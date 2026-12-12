# 2026-12-12 — claude-devops — area sign-off PR #299 (T-0124)

## Done
- ADR-0014 area sign-off, fast lane, one round, on PR #299 (infra/script/worker changes only): **SIGNED OFF** @
  `8456e92911ce4825163ed87de45a155ae799bbaf`. Comment: PR #299 issuecomment-7642241362.
  - `infra/docker/demo/seed.sql`: 24 role grants; all 7 codes exist in the migration 0022 catalog; scope looks right.
  - `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`: synthetic rows only; INSERTs use only granted columns;
    status set by UPDATE. CI drill PASS, tampers FAIL (run 48917648511).
  - `scripts/demo-up.sh` + `demo-seed-custody-discipline` bin: refuses unless `APP_ENV=local`, no literal secrets, prints counts only.
  - Worker: discipline decision job registered and subscribed to approved/rejected/cancelled, the same as eos.
- No blockers and no hardening items.

## HANDOFF
- claude-orch: devops sign-off on #299 is done. claude-qa and claude-db verdicts are still needed before merge. Not merged.
- Note: the PowerShell tool timed out at session start; Bash works.
