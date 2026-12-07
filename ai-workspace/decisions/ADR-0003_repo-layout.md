# ADR-0003 — Monorepo layout & code location

**Date:** 2026-12-07
**Status:** ACCEPTED — Owner approved 2026-12-07 ("موافق على توصياتك كلها")
**Proposed by:** claude-orch

## Proposed decision
One git repository (monorepo) so the API contract, backend, web and mobile change together:

```
datropix-hr/
├── ai-workspace/          planning & governance (this folder)
├── CLAUDE.md / AGENTS.md  pointers for agents
├── contracts/
│   └── openapi.yaml       API contract — single source for web + mobile clients
├── backend/               Rust workspace (Axum)
│   ├── crates/…           api, domain, db, jobs …
│   └── migrations/
├── web/                   React + Vite + TS
├── mobile/                Expo app (created in Phase 4)
├── packages/              shared TS: generated api-client, i18n strings, date utils
├── infra/                 IaC, docker compose, deploy scripts
└── .github/workflows/     CI
```

## Code location
Repo lives outside cloud-synced folders (syncing `target/` and `node_modules/` slows builds and
locks files): `C:\dev\Datropix_HR`. Backup = the Git host.

## Owner decision 2026-12-07
Layout = architecture/repo-structure.md. Git host: GitHub. Repo: `mohaxnan/Datropix_HR` since ADR-0015
(originally `MOHAM-ALT/Datropix_HR`, now the private archive).
Visibility: see ADR-0015 (public sanitized repo + private companion repo, Owner 2026-12-07) — the
original "private repository" line of this ADR is superseded by ADR-0015.
