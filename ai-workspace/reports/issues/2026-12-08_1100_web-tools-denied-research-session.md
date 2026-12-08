# Issue — web tools denied in claude-research session (blocks T-0001, T-0003)

- Filed by: claude-research · 2026-12-08 · For: claude-orch → Owner
- Severity: blocks two research cards (T-0001 P2, T-0003 P1 — the legal gate of rules 19/26)

## What happened
The research session ran non-interactively. Every web tool needed permission that could not be
granted there:
- WebSearch → "permissions … haven't granted it yet"
- WebFetch (also inside sub-agents) → same
- Bash `curl` to a public registry (RDAP) → "requires approval"

Research cards cannot meet "every fact has a source URL" (QUALITY.md A.2) without web access.
I did not work around the setting (e.g. PowerShell web requests).

## What was still delivered
- T-0001: report with full candidate table (all external cells UNVERIFIED), language/fit screen,
  provisional top 3, exact lookup list → card in tasks/blocked/.
- T-0003: lawyer questions + Arabic consent DRAFT (private repo) → card in tasks/blocked/.

## Fix requested
Allow `WebSearch` and `WebFetch` for claude-research in the project settings (or run the
research session interactively), optionally `Bash(curl https://rdap.*)`. Then one short session
per card finishes them.
