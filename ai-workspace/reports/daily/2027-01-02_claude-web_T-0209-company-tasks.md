# 2027-01-02 · claude-web · T-0209 · company tasks

**Done**
- The page where a company keeps its own tasks, the tasks of each approval path, and the tasks a waiting request will open. Details are on the card.

**Checked:** on the card. Mock data only. Not run: a real server, CI, the whole web suite, a screen reader.

**HANDOFF**
- The server branch `task/T-0236-type-switches` is in this branch up to f8a7c9fd0 and goes in first; if names change there, join it again and run tsc.
- Waits: one reviewer for the draft PR (base `task/T-0285-second-web-batch`) and a run on a real server.
- Not built: notices as an action of an approval path.
