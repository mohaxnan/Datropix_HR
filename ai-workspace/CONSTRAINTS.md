# CONSTRAINTS & OPERATING RULES
## Datropix HR (working codename — final product name not chosen yet)

> READ THIS FILE FIRST. BEFORE ANY CODE. BEFORE ANY SUGGESTION.
> Project Owner: @mohmmed (the human owner — the only one who approves locked changes)
> Orchestrator: claude-orch (see team/ROSTER.md)
> Current phase: see STATUS.md — it is the ONLY place the current phase is written.
> Version: 1.7 — 2026-12-10 (§4: Keycloak as non-Rust server component #2, ADR-0017 — accepted by the Owner in chat with claude-orch 2026-12-10, O-K4). Previous: 1.6 — 2026-12-07 (public-repo redaction of rules 17–27, T-0037)
> Previous: 1.5 — 2026-12-07 (accepted ADR-0002 A1, 0004, 0010, 0011; date rule; Jisr rules 18–19 aligned)

---

## 1. SOURCE-OF-TRUTH ORDER

When two sources disagree, the higher one wins:

```
1. Owner's explicit written instruction (in chat or a signed decision)
2. CONSTRAINTS.md (this file)
3. decisions/ (ADRs with status ACCEPTED)
4. phases/PHASE<N>_*.md (current phase scope)
5. tasks/ cards
6. knowledge/ and context/
```

If you find two files that disagree, do NOT pick one silently:
file an issue in reports/issues/ and tell claude-orch.

---

## 2. CONFLICT WARNING PROTOCOL

If an instruction conflicts with this file, an accepted decision, the phase scope,
or another agent's locked files, respond with:

```
WARNING: CONFLICT DETECTED
This instruction conflicts with: [file + section]
Reason: [clear explanation]
Recommended action: [what to do instead, or which phase it belongs to]
Requires Owner's explicit written approval to proceed.
```

Never silently execute a conflicting instruction. Log it in your daily report.

---

## 3. WHAT THIS PROJECT IS

A cloud (SaaS) HR system for companies in Saudi Arabia — a stronger, more stable
alternative to existing HR systems. Every subscribing company is a tenant; its data is fully
isolated from every other company.

Full picture: vision/VISION.md · Roadmap: vision/PHASES_MAP.md

---

## 4. LOCKED TECH STACK

Changing any line requires Owner approval + an ADR in decisions/.

```
Web frontend:   React + Vite + TypeScript
UI:             Tailwind CSS + shadcn/ui + Motion (animations), full Arabic RTL
Backend:        Rust + Axum
Database:       PostgreSQL with Row Level Security (RLS) for tenant isolation
Mobile:         React Native + Expo (iOS + Android, one codebase)
File storage:   S3-compatible object storage in a Saudi region
Hosting:        AWS Saudi region (fallback Azure Saudi Arabia East) — ADR-0004
                 Exception: STAGING with SYNTHETIC data only may run in AWS UAE (me-central-1)
                 until AWS KSA is live; no real personal data, no real connector secrets there.
Jobs:           PostgreSQL job queue (ADR-0010) — no Redis/SQS/Kafka
Browser-runner: Playwright TypeScript sidecar (ADR-0011) — non-Rust server component #1;
                no business logic, no secret storage, no DB access
Identity (IdP): Keycloak (ADR-0017) — non-Rust server component #2 (Java). Apache-2.0, CNCF.
                Self-hosted by us in the Saudi region, own PostgreSQL instance, never SaaS.
                Version pinned (exact 26.x patch >= 26.8.2, image by digest); realm config as code.
                Authentication only: no business logic, no tenancy/roles/permissions (those stay in Rust).
                It stores credentials (password hashes, OTP secrets) — the only component allowed to.
                No custom Java code (no SPI extensions) without a new ADR.
PDF generation: Typst (Arabic PDFs)
QR:             qrcode crate (generate) · rxing crate (backend decode) · Expo camera (mobile)
Onboarding UI:  driver.js (AI assistant highlights)
AI assistant:   light model (Claude Haiku class)
Build tool:     Claude Code (all code is ours — no Lovable / no-code builders)
```

NOT allowed without Owner approval + ADR:
```
✗ Any other backend language or framework (Node/Express, NestJS, Django, Go...)
  (exceptions: browser-runner per ADR-0011, Keycloak per ADR-0017 — and only within their rows above)
✗ Any ORM/DB library that bypasses RLS or connects as a superuser / BYPASSRLS role
✗ Hosting or storing customer data outside Saudi Arabia (synthetic-only staging exception above)
✗ Firebase / Supabase / Lovable / any hosted BaaS holding customer data
✗ Adding a paid third-party service
✗ A new major dependency (framework-level) — small utility crates/packages are OK
  but must be listed in the task report
```

---

## 5. NON-NEGOTIABLE RULES (from the project plan)

### Stability
1. Automated tests for every feature — payroll most of all.
2. Nothing merges unless ALL tests pass automatically in CI.
3. A separate staging environment; nothing reaches customers without passing it.
4. Monitoring that alerts on failure + daily database backup.

### Tenant isolation
5. Every tenant-owned table has `tenant_id` and an RLS policy. No exceptions.
6. The application connects with a DB role that is NOT superuser and NOT BYPASSRLS.
7. Every new tenant-owned table ships with an isolation test proving tenant A
   cannot read/write tenant B's rows.

### From day one (not "later")
8. Audit log: who changed what, when — mandatory for payroll and permissions.
9. Hijri + Gregorian dates, Arabic + English UI, RTL correct.
10. Saudi Personal Data Protection Law (PDPL) compliance.
11. Government integrations (Mudad, GOSI, Qiwa, Muqeem) are designed for in the data
    model from day one, even though they are built in Phase 6.

### AI assistant
12. The assistant fills and points; the final click is always the user's
    (especially payroll and approvals).
13. It runs with the same permissions as the current user — never more.
14. It answers from the system's user guide, not from invention.

### Paper forms (QR)
15. The QR code contains only a random ID — never personal or sensitive data.
16. AI-read fields are a draft; a human reviews and confirms before saving.

### Connector credentials (migration and sync)
17. Never ask for, see, or store a customer's password for a third-party system. Only encrypted,
    consented connection secrets are kept (private connector ADRs).
18. Prefer a read-only key. The key/session is kept (encrypted) only while the connection is active;
    Disconnect deletes it immediately, including browser-runner state.
19. External tenants are blocked from any non-Open-API channel until the legal review (T-0003) is DONE.

---

### Quality first (ADR-0007) — added v1.3
28. Speed is never a reason to cut quality. No product code before the BLUEPRINT is approved.
29. Build order follows architecture/build-order.md. A module never starts before its dependencies.
30. Multi-tenant from day one even with one company. No company-specific hard-coding:
    company differences are settings, not code.
31. Changeable by design: name/colors/logo/fonts via theme config; behavior via settings and
    feature flags; external systems via adapters.
32. New ideas go to IDEAS.md — never into the task you are working on.

### Side-by-side with an existing HR system (ADR-0006, private) — added v1.2
24. Connecting the pilot company's own HR system, ClickUp and Google Drive accounts is allowed (Phase 3).
25. Connector credentials live only in the secret store — never in code, logs, or ai-workspace.
26. Any write into an external system needs preview + human confirmation + read-back
    verification + audit entry. Payroll confirmation and EOS approval in the external HR system
    stay manual. No external customer connected via a non-Open-API channel before legal sign-off.
27. Moving any module off the external system needs a matching comparison report + Owner approval.

### Competitor reference (Jisr) — added v1.1 at Owner's request
20. Learn Jisr's features, flows, fields and rules; design our own UI, text and code. Never copy
    Jisr screens, wording, logos or code.
21. No real personal data from any connected account enters this repo — anonymized examples only.
22. No third-party credentials, cookies, tokens or keys in any file. AI agents never crawl or sweep
    third-party systems.
23. Jisr behavior is a reference, not law: rules are verified against official sources first.
    Details: private repo `knowledge/jisr/README.md`.
    Sensitive knowledge never enters this public repo — see PRIVATE-REPO.md.

## 6. CODE STANDARDS

- Code, comments, identifiers, logs, commit messages, API docs: English only.
- Arabic: allowed in ai-workspace markdown, UI translation files, and chat.
- No secrets in code or in ai-workspace. Use .env (gitignored) + .env.example.
- Every new env variable goes into .env.example the same day.
- Money: never floating point. Use integer halalas or a fixed-decimal type.
- Dates: instants (when something happened) = TIMESTAMPTZ in UTC. Civil dates (birth, contract start,
  iqama expiry, leave day) = DATE, never a timestamp. If the source document is Hijri, ALSO store the Hijri
  value + `calendar_source` (no round-trip conversion). Display Hijri/Gregorian per user setting.
- Every API endpoint is documented in the OpenAPI contract.
- Every DB change is a migration file. Never edit an already-merged migration.

---

## 7. MULTI-AGENT RULES (summary — full detail in PROTOCOL.md)

1. No work without a task card. No task card without an owner.
2. One task = one owner agent. Claim it before you touch anything.
3. Only edit files inside your task's declared "Files / areas locked" list.
4. Never edit a file locked by another active task. Ask claude-orch.
5. You never review your own work. Review is done by a different agent.
6. Every session ends with a daily report including a HANDOFF section.
7. Found a bug? File it in reports/issues/ immediately, even if not yours.
8. Only claude-orch edits STATUS.md, tasks/BOARD.md columns, and phase files.

---

## 8. HOW TO START ANY SESSION

1. Read CONSTRAINTS.md (this file)
2. Read STATUS.md
3. Read PROTOCOL.md (first session only, then when it changes)
4. Read your role in team/ROSTER.md
5. Open your task card in tasks/active/ (or claim one from tasks/backlog/)
6. Read the last daily report / handoff for that task
7. Work
8. File daily report with HANDOFF in reports/daily/

---

This file may only be modified by the Owner, or by claude-orch with the Owner's
explicit written approval. Every change bumps the version and is logged in a daily report.
