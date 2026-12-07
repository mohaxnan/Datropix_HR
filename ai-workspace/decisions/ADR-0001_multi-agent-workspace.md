# ADR-0001 — Multi-agent workspace & governance

**Date:** 2026-12-07
**Status:** ACCEPTED (Owner asked claude-orch to set up the workspace this way, 2026-12-07)
**Decided by:** Owner

## Context
Several AI agents (Claude Code sessions) will build the project in parallel. Without
structure they lose context between sessions, overwrite each other's files, and drift
out of scope. A previous project's workspace (VAS) showed the value of a constraints
file, phase files, decisions and mandatory reports, but also showed failure modes:
the current phase written in several files that disagreed, no agent roles, no file
locking, an unused task folder, and no handoff between sessions.

## Decision
- `ai-workspace/` holds all planning; code lives beside it (ADR-0003).
- CONSTRAINTS.md = rules; STATUS.md = the ONLY place for current phase/state.
- Roles and write zones in team/ROSTER.md; claude-orch coordinates.
- Task cards move through backlog → active → review → done (or blocked), each with one
  owner and an explicit file-lock list (PROTOCOL.md).
- Mandatory daily report with HANDOFF; independent review before done.
- Root `CLAUDE.md` and `AGENTS.md` point every tool to the workspace automatically.

## Consequences
+ Any fresh agent can continue from files alone.
+ Parallel work without file collisions.
− Some overhead per task (card, report, review). Accepted: it is cheaper than rework.
