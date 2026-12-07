# ADR-0008 — The Jisr connector is a product feature, not an agent task

**Date:** 2026-12-07
**Status:** ACCEPTED (Owner requirement, 2026-12-07) · point 3 amended by a private ADR (ADR-0009)

## Owner's requirement
Pulling data through an AI agent is not the goal. The goal is a stable, built-in way to connect
ANY company's Jisr account: the customer opens our app, enters their Jisr API credentials (or
connects their account), and the system pulls everything automatically and keeps it in sync —
no VS Code, no agents, no manual work. Works for the pilot company today and every future customer.

## Decision
1. **Jisr Connector = a module of our product** (Phase 3), configured per tenant in
   Settings → Integrations → Jisr: enter key/secret + org slug → test connection → choose what
   to sync → first full import → scheduled incremental sync, with a status page (last sync, errors).
2. Same connector serves both uses: side-by-side sync (ADR-0006, private) and full migration (Phase 7).
3. Official Open API first; data not in the Open API → guided Excel export → upload → AI column
   mapping → validation summary. Both paths land in the same internal model. Point 3 was later
   amended by a private ADR (ADR-0009).
3b. **Always live (Owner requirement):** Jisr data changes every day (employees join/leave, loans
   open/close). The connector keeps a continuous mirror: frequent incremental sync, Jisr webhooks
   where they exist (employee changes, payroll confirmation), detection of records removed in Jisr,
   a "refresh now" button on every screen, and "last updated" shown everywhere. Nothing is a
   one-time copy. Each company's connection is separate (multi-tenant).
4. Built behind an adapter interface (`IntegrationSource`) so ClickUp, Google Drive, legacy systems
   and future HR systems plug in the same way.
5. The reference-map work is the engineering input for this connector (private repo) — not a data
   pull. Agents never pull customer data.

## Consequences
+ Onboarding any new company = a settings screen, minutes not days.
- Some Jisr data only via file upload until Jisr opens more API (acceptable, documented to customer).
