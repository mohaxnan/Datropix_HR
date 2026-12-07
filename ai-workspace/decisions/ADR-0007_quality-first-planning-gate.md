# ADR-0007 — Quality first: complete blueprint before code, built to grow

**Date:** 2026-12-07
**Status:** ACCEPTED (Owner decision in chat, 2026-12-07)
**Decided by:** Owner

## Owner's words (summary)
Speed does not matter; arriving with something complete, excellent and easy to extend does.
Everything must be ready before we start: clear goals, clear phases, a clean file structure,
the right build order — so nothing built early breaks something built later, and the project
never grows into something nobody understands. Later the Owner must be able to change the
look, add features, adjust anything. One company now (the pilot); later sell subscriptions to
other companies (multi-tenant) with an owner/platform console.

## Decision
1. **Planning gate.** No product code (Phase 1+) until the BLUEPRINT is complete and the Owner
   approves it: architecture, domain model, build-order map, module specs, design-system direction.
2. **Build order follows dependencies, not wishes.** A module starts only when everything it
   depends on is done (architecture/build-order.md).
3. **Multi-tenant from day one, one tenant in use.** The pilot company is tenant #1. Every table, permission
   and setting is tenant-scoped now, so selling to company #2 needs no rewrite.
4. **Built to change:** product name, colors, logo, fonts in one theme/config (design tokens);
   per-tenant settings and feature flags instead of hard-coded behavior; connectors behind adapters;
   modules with clear boundaries that talk only through defined interfaces.
5. **Mid-way ideas never interrupt the current task.** They go to IDEAS.md, claude-orch triages
   them into the right phase. Nothing is lost; nothing jumps the queue.
6. **Size control:** small modules, one responsibility each; every folder has a short README;
   context/code-structure.md kept current; no file grows past a reviewable size without a split.

## Consequences
+ Slower start, much lower risk of rework; any agent can understand the codebase later.
- Phase 0 grows (blueprint deliverables T-0018…T-0022). Accepted by the Owner.
