# TEAM ROSTER — Agents, Roles, Ownership

All agents are Claude Code sessions unless stated otherwise. One session = one role.
Start each session by telling the agent its role, e.g.:

> "You are claude-backend. Read ai-workspace/CONSTRAINTS.md, STATUS.md, PROTOCOL.md
>  and team/ROSTER.md, then continue your active task."

---

## Humans

| ID | Who | Authority |
|----|-----|-----------|
| owner | @mohmmed | Final say. Approves: stack changes, ADRs, phase start/close, payroll rules, legal, anything customer-facing. |

---

## Agents

Each role (except the external reference-map agent) is defined as a Claude Code agent in `.claude/agents/<id>.md` — claude-orch dispatches them per task card, each card in a fresh session named `<role> · <card>` (ADR-0014). Their long-term memory is their notebook plus the AREA.md files of their zone.

| Agent ID | Role | Owns (default write zones) | Active from |
|----------|------|----------------------------|-------------|
| claude-orch | Orchestrator / tech lead. Plans phases, writes and assigns task cards, keeps STATUS.md and BOARD.md true, runs phase acceptance, resolves conflicts. Writes little production code. | ai-workspace/** (STATUS, BOARD, phases, decisions, CONSTRAINTS with approval) | Phase 0 |
| claude-research | Non-code research: naming, trademarks, third-party API terms, PDPL, government integration docs (Mudad/GOSI/Qiwa/Muqeem), Saudi labor law rules for payroll/leave. | ai-workspace/knowledge/**, reports/analysis/** | Phase 0 |
| claude-backend | Rust/Axum API: kernel, platform + service crates, handlers, worker, OpenAPI. | backend/crates/** except db/ + connectors/ + services/integrations/, backend/bins/**, contracts/openapi.yaml (with lock) | Phase 1 |
| claude-db | PostgreSQL specialist: schema, migrations, RLS, DB roles, definer functions, db crate, performance. | backend/migrations/**, backend/crates/db/**, DB parts of infra/docker/** | Phase 1 |
| claude-ux | UX + Arabic product language: flows, text wireframes, UI copy, usability/accessibility review. Writes no production code. | ai-workspace/specs/ux/**, docs/user-guide/** | Phase 1 |
| claude-security | Security + privacy reviewer: tenant isolation, auth, secrets, encryption, PDPL; tries to break things. | ai-workspace/reports/security/** | Phase 1 |
| claude-web | React/Vite web app, UI system (Tailwind/shadcn/Motion), RTL, i18n, Hijri display. | web/**, packages/ui/** (if created) | Phase 1 |
| claude-devops | Repo tooling, CI/CD, staging + production infra, monitoring, backups, secrets handling. | infra/**, .github/**, docker/compose files, root tooling configs | Phase 1 |
| claude-qa | Independent reviewer and tester. Isolation tests, payroll test suites, E2E, security review. Never reviews its own code. | tests/e2e/**, reports/reviews/**; may add tests anywhere when assigned | Phase 1 |
| claude-jisr | Reference-map advisor (external session, read-only). Writes only to the private knowledge folder. No product code. | private repo `knowledge/jisr/**` | Phase 0 |
| claude-connectors | Integrations specialist: Jisr (Open API; other channels per private ADRs), ClickUp, Google Drive, biometric devices. Owns adapters, sync engine, contract tests, alerts. | backend/crates/connectors/**, backend/crates/services/integrations/**, browser-runner/** | Phase 3 |
| claude-mobile | React Native + Expo app, offline mode, camera/QR scanning. | mobile/** | Phase 5 |

Other tools (Copilot, GPT, Cursor…) may take a role only if the Owner adds them here
with an agent ID. They follow the exact same rules.

---

## Specialists keep a notebook
Each agent ID has team/notebooks/<agent-id>.md — its long-term memory. One specialist per area so
it follows every change in that area over time. Read it first, update it last (START_HERE.md §4).

## Rules of the roster

1. An agent writes only inside its zones + its task card's lock list (PROTOCOL.md §3).
2. Cross-zone work (e.g. backend + web for one feature) = split into two linked cards,
   connected by the API contract, not one agent editing both.
3. claude-orch may reassign a stalled task (no daily report for 2 sessions) and notes it in BOARD.md.
4. Several sessions of the same role at once is allowed only on different cards with
   non-overlapping locks. Suffix the ID: `claude-backend-2`.

---

## Suggested parallel lanes per phase

| Phase | Lanes running at the same time |
|-------|--------------------------------|
| 0 | claude-research (naming, legal, PDPL, gov) · claude-orch (decisions) |
| 1 | claude-devops (repo, CI, staging) → then claude-backend ‖ claude-web ‖ claude-qa |
| 2 | claude-backend (tenants/auth/RLS/audit) ‖ claude-web (login, admin screens) ‖ claude-qa (isolation suite) |
| 3 | claude-connectors (connector-jisr, browser-runner) ‖ claude-backend (alerts, workspace API, mirror slices) ‖ claude-web (Today board, Employee 360) ‖ claude-qa · prod env (T-0024) DONE before start |
| 4 | one backend+web pair per module (time → leave → payroll → loans → eos → custody → discipline) ‖ claude-qa (comparison reports) |
| 5 | claude-mobile ‖ claude-backend (mobile endpoints, sync) ‖ claude-qa |
| 6 | cutover per module ‖ claude-qa ‖ claude-orch (feedback → backlog) |
| 7 | parallel tracks: gov integrations · QR paper forms · AI assistant · other tenants |
