# SPECS — what each module must do (Phase 0, before code)

One file per module: `specs/<module>.md` (template: templates/module-spec.md).
Sources: Owner interviews and reference map (private repo), Saudi rules (knowledge/saudi-labor-rules.md). Written by claude-orch, approved by the Owner.
A module may enter a build phase only when its spec is APPROVED.

| Module | Spec | Status |
|--------|------|--------|
| Platform core (tenancy, identity, access, audit, secrets) | platform-core.md | APPROVED v1.0 + §13 amendments (Owner review with Phase 2 sign-off) |
| Request & approval engine | approvals-engine.md | APPROVED v1.0 |
| Jisr connector | private repo | APPROVED v1.0 |
| Workspace: Today board + Employee 360 | workspace-today-and-employee-360.md | APPROVED v1.0 |
| ClickUp / Drive / biometric connectors | — | after Phase 2 approval |
| Phase 4 domain modules (time, leave, payroll, loans, eos, custody, discipline) | — | after labor-law research (T-0006) |
