# PROJECT STRUCTURE — planning vs code

## Two kinds of content

| | Planning (this folder) | Code |
|---|---|---|
| Path | `C:\dev\Datropix_HR\ai-workspace\` | `C:\dev\Datropix_HR\` (repo root, ADR-0003) |
| Contains | Rules, phases, tasks, decisions, reports, knowledge | backend/ (Rust), web/ (React), mobile/ (Expo), contracts/, infra/ |
| Who writes | claude-orch (structure), every agent (own cards + reports) | Implementation agents, inside their locks |

An agent reading ai-workspace must NOT look here for source code — there is none.

## Current state (2026-12-07)

Location: `C:\dev\Datropix_HR` (outside any cloud-synced folder).
Private companion repo (sensitive knowledge): `C:\dev\Datropix_HR-private` — see PRIVATE-REPO.md.

```
C:\dev\Datropix_HR/
├── CLAUDE.md                              ← auto-loaded by Claude Code: points here
├── AGENTS.md                              ← same pointer for other AI tools
└── ai-workspace/                          ← planning
```

Code repo: will be initialized in this same folder by T-0007 (git init). ai-workspace stays at
the repo root. Backup = the Git host (GitHub), not OneDrive.
