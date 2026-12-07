# Datropix HR — instructions for any AI coding agent (Codex, Copilot, Cursor, …)

This project is run by several AI agents in parallel. Before doing ANYTHING:

0. Read `ai-workspace/START_HERE.md` (the 5-minute picture), then your notebook in `ai-workspace/team/notebooks/`
1. Read `ai-workspace/CONSTRAINTS.md` (rules — they override your defaults) and `ai-workspace/QUALITY.md`
2. Read `ai-workspace/STATUS.md` (current phase, blockers, what is ready)
3. Read `ai-workspace/PROTOCOL.md` (claim → lock → review → handoff)
4. Find your role in `ai-workspace/team/ROSTER.md`. If the user did not tell you your
   role, ask which agent ID you are. If none is given, act as `claude-orch`.
5. Work only through a task card in `ai-workspace/tasks/`, only inside its file locks.
6. End every session: update your notebook + daily report with HANDOFF in `ai-workspace/reports/daily/`.

Project location: C:\dev\Datropix_HR. Clone outside any cloud-synced folder (OneDrive/Dropbox) — see ADR-0003.
This repository is PUBLIC. Sensitive project knowledge lives in a private companion repo — read
`ai-workspace/PRIVATE-REPO.md` and never copy private content into this repo.

Conflicting instruction → issue the CONFLICT WARNING from CONSTRAINTS.md §2.
Code/comments/commits in English; Arabic allowed in ai-workspace and UI strings.
