# AGENT NOTEBOOKS — the long-term memory of each specialist

Each specialist agent owns ONE notebook: `<agent-id>.md`. Sessions end, chats are lost, notebooks
stay. A new session of the same role becomes the same expert by reading its notebook.

Rules
- Read your whole notebook at the start of every session. Update it before you stop.
- Only you write your notebook (claude-orch may add a note under "Messages from orch").
- Keep it current, not long: replace stale facts instead of appending forever (max ~300 lines).
- Facts about the project belong in specs/architecture/knowledge — the notebook points to them.

Template: ../../templates/notebook.md
