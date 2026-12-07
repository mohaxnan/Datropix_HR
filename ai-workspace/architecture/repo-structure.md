# REPO STRUCTURE (final tree — where everything goes)

> Status: APPROVED v1.0 (Owner 2026-12-07) (T-0018) · supersedes the sketch in ADR-0003 · Approval: Owner

```
C:\dev\Datropix_HR\                     (git repo root)
├── CLAUDE.md · AGENTS.md               agent entry points → ai-workspace/START_HERE.md
├── README.md                           human setup guide (clone → running in < 30 min)
├── .env.example                        every env var, documented, no secrets
├── ai-workspace/                       planning & governance (no code)
├── contracts/
│   └── openapi.yaml                    THE API contract (single source for web + mobile clients)
├── backend/                            Rust workspace
│   ├── Cargo.toml                      workspace members, shared dependency versions
│   ├── rust-toolchain.toml
│   ├── crates/
│   │   ├── kernel/ runtime/ db/        layer 0
│   │   ├── platform/                   layer 1: tenancy/ identity/ access/ audit/ secrets/ jobs/ files/
│   │   ├── services/                   layer 2: approvals/ alerts/ documents/ integrations/
│   │   ├── connectors/                 layer 2: jisr/ clickup/ gdrive/ biometric/
│   │   ├── domain/                     layer 3: people/ time/ leave/ payroll/ loans/ eos/ custody/ discipline/
│   │   └── experience/                 layer 4: workspace/ comparison/ reports/ platform-admin/
│   ├── bins/
│   │   ├── api/                        Axum server
│   │   └── worker/                     job runner
│   ├── migrations/                     ordered SQL migrations (one linear sequence)
│   └── tests/                          cross-crate integration tests, isolation suite
├── browser-runner/                     headless-browser service for connector channels (ADR-0011)
├── web/                                React + Vite + TS
│   └── src/
│       ├── app/                        routing, providers, layout shell
│       ├── modules/<module>/           one folder per product module (mirrors backend modules)
│       ├── components/ui/              shadcn primitives (themed)
│       ├── components/common/          shared composed components
│       ├── lib/                        api client wrapper, dates, money, permissions
│       └── styles/                     tokens.css (design tokens), globals
├── mobile/                             Expo app (Phase 5)
├── packages/                           shared TypeScript
│   ├── api-client/                     GENERATED from contracts/openapi.yaml — never edited by hand
│   ├── i18n/                           ar.json / en.json per module
│   ├── design-tokens/                  tokens source → CSS vars (web) + TS (mobile)
│   └── date-utils/                     Hijri (Umm al-Qura) ↔ Gregorian, formatting (web + mobile)
├── infra/                              IaC, docker-compose.yml, deploy scripts, monitoring
├── docs/
│   └── user-guide/                     end-user guide (also the AI assistant's knowledge, Phase 7)
└── .github/workflows/                  CI
```

## Naming rules
- Rust crates: `kebab-case` folder, `snake_case` crate name; one crate = one module.
- DB tables: `snake_case`, plural, prefixed by module (`people_employees`, `payroll_runs`) so ownership is visible.
- API paths: `/v1/<module>/<resource>`; JSON fields `snake_case`; enums `UPPER_SNAKE`.
- Web module folders mirror backend module names exactly.
- Migrations: `NNNN_<module>_<what>.sql`, sequential, never edited after merge.

## Where new things go (decision table)
| You are adding… | It goes in… |
|-----------------|-------------|
| A new business capability | a new crate in the right layer + an ADR if it changes boundaries |
| A new external system | `connectors/<name>/` implementing `IntegrationSource` |
| A per-company behavior difference | a tenant setting or feature flag in `tenancy` — never an `if tenant == …` |
| A new screen | `web/src/modules/<module>/` + strings in `packages/i18n` |
| A new endpoint | `contracts/openapi.yaml` FIRST, then backend, then regenerate client |
| A color/size/font | `packages/design-tokens` only |

## Size limits (review-enforced)
- Source file > ~400 lines → split. Function > ~60 lines → split.
- Every folder at module level has a README.md (purpose, public interface, what must not go here) that links to its AREA.md (ADR-0014: invariants, how to change safely, guarding tests, dependents).
