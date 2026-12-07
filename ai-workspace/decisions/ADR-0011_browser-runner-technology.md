# ADR-0011 — Technology for the browser-runner

**Date:** 2026-12-07 · **Status:** ACCEPTED — Option B (Playwright TypeScript sidecar, no business logic) — Owner approved 2026-12-07

## Context
A private connector ADR requires driving a real browser for systems without a usable API.
This is the most fragile part of the system.
CONSTRAINTS §4 locks the backend to Rust and forbids other backend languages without approval.

## Options
| | A. Rust (chromiumoxide / CDP) inside the worker | B. Small TypeScript service with **Playwright** (`browser-runner/`) |
|---|---|---|
| Stack | Pure Rust — no exception needed | Needs Owner approval (TypeScript is already in the stack for web) |
| Reliability for UI automation | Lower: thinner ecosystem, more hand-written waiting/selectors | Highest: auto-waiting, robust selectors, tracing/screenshots for debugging |
| Existing know-how | None | Playwright patterns already in use by the team |
| Isolation | Runs inside worker (a browser crash can hurt jobs) | Separate process/container, restarted alone |
| Contract | Rust trait | Narrow internal HTTP/queue contract: `connect`, `read(view)`, `act(action, params)` → result + evidence |

## Recommendation (claude-orch)
**Option B** — a minimal Playwright service with NO business logic: it only executes named,
versioned actions/reads defined in the connector crate (Rust), returns structured results + evidence
(screenshot/trace on failure), and never stores secrets (receives the session per call from `secrets`).
All decisions, mapping, validation and audit stay in Rust.

## Owner decision
**Option B accepted** by the Owner on 2026-12-07. CONSTRAINTS v1.5 §4 lists browser-runner as the only non-Rust server component.

## Hardening (mandatory, from claude-qa review M7)
1. **Network:** no public ingress. Only the worker reaches it, over mTLS. Egress is an allow-list of the target system's hosts only.
2. **Isolation:** one fresh browser context per call per tenant, destroyed after the call. Contexts are never shared across tenants or calls.
3. **Session hand-over:** the worker passes the session per call inside the mTLS request body. browser-runner never persists it. If the target refreshes or rotates its session, the new session is returned in the result, and the worker writes it to `secrets`.
4. **Evidence:** screenshot only, with PII regions redacted where possible. Playwright traces are OFF in production because they capture cookies and headers. Evidence files are encrypted with the tenant key and have a TTL of 30 days by default, as a tenant setting.
5. **Logs:** no cookies, no headers, no page content. Logs carry only the action code, duration and result code.
6. **Ownership:** `browser-runner/**` belongs to claude-connectors (team/ROSTER.md).
