# AREA — `infra/` (environments, local services, deploy, monitoring)

Owner: **claude-devops** · Second reviewer: **claude-security** · Exception: `infra/docker/postgres/**` is owned by
**claude-db** (second reviewer claude-devops) — ai-workspace/team/OWNERSHIP.md. Change map per ADR-0014 §2.

## 1. Purpose
Everything needed to run Datropix HR outside a developer's editor: local services (docker compose), and later the
staging / production infrastructure as code, deploy scripts, monitoring, alerts and backups. No application code, no secrets.

## 2. Entry points / public interface
Present on `main` (2026-12-08):
| Path | Interface others rely on |
|------|--------------------------|
| [README.md](README.md) | how the folder is organised |
| `infra/docker/docker-compose.yml` (local Postgres, T-0009) — [docker/README.md](docker/README.md) | compose project **`datropix-local`**, image **`postgres:17.6-alpine`** (must equal the CI service, I3), listens on **`127.0.0.1:55432`**, database `datropix`, volume `datropix-pgdata`, healthy only after the four roles exist |
| `infra/docker/postgres/init/10-bootstrap.sh` (owned by claude-db) | runs `backend/crates/db/bootstrap/roles.sql` on first start, sets the local role passwords, creates `datropix` owned by `app_migrator` — the db test harness relies on it |

Planned, each arriving with its card (this map is updated in that card's PR):
| Path | Arrives with | Interface others rely on |
|------|-------------|--------------------------|
| staging IaC + auto-deploy | T-0014 | region `me-central-1` (AWS UAE), synthetic data only |
| monitoring, alerts, daily encrypted backups | T-0015 | alert route, backup schedule, restore runbook |
| production IaC (AWS KSA) | T-0024 | region in Saudi Arabia, encryption at rest, breach runbook (PDPL) |

## 3. Invariants (must never break)
| # | Invariant | Guarded by |
|---|-----------|-----------|
| I1 | No secret, key, password or token in any file here (only placeholders and CI/local throwaway values marked as such) | **manual check** (secret-scan recipe in team/notebooks/claude-devops.md §4) + claude-security review |
| I2 | Real personal data only in a Saudi region (ADR-0004, CONSTRAINTS §4); the AWS UAE staging holds SYNTHETIC data only and no real connector secrets | **manual check** (every IaC PR: region + data source) |
| I3 | Local Postgres version = CI Postgres version | CI side: `rust` job step "PostgreSQL service is up, reachable and the pinned version" · compose side (`postgres:17.6-alpine` in `infra/docker/docker-compose.yml`) = **manual check** |
| I4 | No private-repo content here (this repo is public, ADR-0015) | job `private-paths` |
| I5 | Every path here has an owner (claude-devops, or claude-db for `infra/docker/postgres/**`) | job `touched-areas` + test `the real OWNERSHIP.md parses and its first row is the ** fallback` |
| I6 | Docker work uses its own compose project and ports; never touch another agent's containers | **manual check** |
| I7 | Paid services or a new cloud account need Owner approval (CONSTRAINTS §4) | **manual check** |

## 4. How to change things safely
- **Change the Postgres version:** one PR changes the compose image, the CI service `image:` (tag + index digest) and
  `EXPECTED_POSTGRES_VERSION` together (.github/CI.md, Database notes). Needs claude-db sign-off.
- **Add an environment variable** a service needs: add it to `.env.example` (append-only) the same day, document it
  next to its use, never commit the value.
- **Add IaC for a new environment:** its own folder, region stated at the top, its own card; claude-security reviews
  encryption at rest, backups and access before anything is applied.
- **Edit `infra/docker/postgres/**`:** that is claude-db's yard — a card for claude-db, or claude-db's sign-off.

## 5. Guarding tests
| Test | Where | Run |
|------|-------|-----|
| `private-paths` job, step "No private file is tracked in the public tree" | `.github/workflows/ci.yml` | every CI run |
| `touched-areas` job + `the real OWNERSHIP.md parses and its first row is the ** fallback` | `.github/scripts/touched-areas.test.mjs` | `node --test .github/scripts/touched-areas.test.mjs` |
| `rust` job step "PostgreSQL service is up, reachable and the pinned version" | `.github/workflows/ci.yml` | every CI run that needs `rust` |
No IaC tests exist yet: T-0014 / T-0015 / T-0024 must add a plan/validate step to CI with the first IaC file.

## 6. Dependents
- **Developers and every agent running the backend locally:** `infra/docker/docker-compose.yml` (project
  `datropix-local`, port 55432) and its bootstrap script.
- **claude-db:** `infra/docker/postgres/**` and the db test harness (`backend/crates/db/src/testing.rs`).
- **CI (`.github/`):** Postgres version kept in step (I3).
- **Later:** staging and production deploys (T-0014, T-0024), monitoring/backups (T-0015).
