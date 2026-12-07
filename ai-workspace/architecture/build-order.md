# BUILD ORDER — the only allowed order

> Status: APPROVED v1.0 (Owner 2026-12-07) (T-0020) · Author: claude-orch · Approval: Owner
> Rule (CONSTRAINTS #29): a module starts only when everything it depends on is DONE.

## Dependency graph

```mermaid
graph TD
  F[Phase 1: repo, CI, kernel, db, web shell, staging, backups] --> T[tenancy]
  F --> I[identity]
  T --> A[access]
  I --> A
  T --> AU[audit]
  T --> S[secrets]
  T --> J[jobs]
  T --> FL[files]
  A --> AP[approvals]
  AU --> AP
  J --> AL[alerts]
  A --> AL
  FL --> D[documents]
  J --> IN[integrations framework]
  S --> IN
  IN --> CJ[connector-jisr]
  IN --> CC[connector-clickup]
  IN --> CG[connector-gdrive]
  IN --> CB[connector-biometric]
  AP --> P[people]
  CJ -. ingest .-> P
  AU --> S
  J --> AP
  AU --> IN
  A --> IN
  FL --> IN
  CC --> AL
  P --> MS[mirror-only slices: requests, leave, pay, loans, violations, custody]
  CJ -. ingest .-> MS
  MS --> W
  P --> W[workspace: Today board + Employee 360]
  AL --> W
  CC --> W
  CG --> W
  P --> TM[time]
  CB --> TM
  TM --> LV[leave]
  LV --> PY[payroll]
  PY --> LN[loans]
  PY --> EOS[eos]
  LN --> EOS
  P --> CU[custody]
  PY --> DI[discipline]
  PY --> CMP[comparison reports]
  D --> EOS
```

## Ordered plan

| Step | Phase | Build | Ready when |
|------|-------|-------|-----------|
| 0b | 1→3 | **Production environment** in KSA (T-0024): must be live, backed up and restore-tested BEFORE step 6 | Phase 3 entry gate |
| 1 | 1 | Repo, toolchains, CI gate, kernel, db (RLS roles), web shell (RTL, tokens, i18n), staging, monitoring, backups | Phase 1 gates |
| 2 | 2 | tenancy (+ legal entities, settings, flags) · identity (login, sessions, MFA) | tenant + Owner login works |
| 3 | 2 | access (roles, permissions, scopes) · audit · secrets · jobs · files | isolation + permission suites green |
| 4 | 2 | approvals engine (generic, with full history) | engine tests green |
| 5 | 3 | integrations framework (provenance, sync runs, health, pause) | contract-test harness ready |
| 6 | 3 | connector READ (Open API) → people mirror | reconciliation test passes on test tenant |
| 6b | 3 | **Mirror-only slices**: tables plus a read API (no calculations) for leave, payroll lines, loans, violations and custody, each owned by its future module crate. Phase 4 adds the native logic to the same crates | Employee 360 tabs have real tables |
| 7 | 3 | alerts + **workspace: "Today" board v1** (sensitive changes, pending requests/violations) | **FIRST VALUE for the Owner** |
| 8 | 3 | connector-clickup (read + create task) → Today board actions + ClickUp items | |
| 9 | 3 | Employee 360 v1 (Jisr data) → + ClickUp → + Drive (connector-gdrive) | |
| 10 | 3 | Write-through actions, one action at a time, each walked with the Owner first | |
| 11 | 3 | connector-biometric | |
| 12 | 4 | people native parts (contracts, identity expiry → expiry alerts), documents generation | |
| 13 | 4 | time → leave → payroll (shadow) → loans → eos → custody → discipline, each with comparison report | |
| 14 | 5 | mobile | |
| 15 | 6 | cutover per module | |
| 16 | 7 | platform-admin, gov integrations, QR forms, AI assistant, other tenants | |

## Parallel lanes (no file overlap)
- During step 5–7: claude-connectors (connector-jisr) ‖ claude-backend (alerts, workspace API) ‖ claude-web (Today board UI against the contract) ‖ claude-qa.
- Domain modules in step 13 run as pairs (backend + web) per module, strictly in the order shown.

## Reading the graph
- Solid arrows mean a **crate dependency** (code). Dotted arrows marked `ingest` mean a **runtime data flow** that the worker wires up. They are not code dependencies, so `people` never depends on connector-jisr, and a tenant without Jisr works.
- Build sequence is the step table above. The graph only proves that nothing is built before what it needs.
