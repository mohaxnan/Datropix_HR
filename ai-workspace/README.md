# AI Workspace — Datropix HR

Shared brain for every agent and human on the project. Planning and coordination
only — no runnable code lives in this folder (see PROJECT_STRUCTURE.md).

> 1. Read CONSTRAINTS.md   2. Read STATUS.md   3. Read PROTOCOL.md   4. Find your role in team/ROSTER.md

---

## Folder map

```
ai-workspace/
├── START_HERE.md       5-minute picture for any new agent. READ FIRST.
├── QUALITY.md          The quality bar every piece of work is reviewed against.
├── CONSTRAINTS.md        Rules, locked stack, conflict protocol. READ FIRST.
├── STATUS.md             Current phase, blockers, what is ready. ONLY place for "now".
├── PROTOCOL.md           How agents work together: claim, lock, review, handoff.
├── PROJECT_STRUCTURE.md  Where the code lives vs. where planning lives.
├── README.md             This file.
│
├── IDEAS.md            Parking lot for every new idea — triaged into phases, never lost.
├── architecture/       BLUEPRINT: system, modules, repo tree, domain model, build order, design.
├── specs/              One spec per module — what it must do. Approved before it is built.
├── vision/
│   ├── VISION.md         The product: what, who, pillars (from the Owner's plan).
│   └── PHASES_MAP.md     Full roadmap Phase 0 → 6 with gates.
├── phases/               One file per phase: deliverables, gates, out-of-scope.
├── decisions/            ADRs — WHY things are built this way. README.md = index.
├── team/ROSTER.md        Agents, roles, write zones, parallel lanes.
├── team/notebooks/       Each specialist's long-term memory (one file per agent).
├── tasks/
│   ├── BOARD.md          One-page view of every card.
│   ├── backlog/ active/ blocked/ review/ done/   Card files by status.
├── reports/
│   ├── README.md         Reports index.
│   ├── daily/            Mandatory after every session (with HANDOFF).
│   ├── issues/           Bugs — file immediately.
│   ├── reviews/          Independent reviews of tasks.
│   └── analysis/         Research and deep-dive reports.
├── knowledge/            Domain facts: glossary, PDPL, gov integrations, labor rules, runbooks.
├── context/              Code map: how the codebase is organized (updated as code grows).
├── (conversations/)      Owner conversations — private repo only (see PRIVATE-REPO.md).
└── templates/            Task card, daily report, issue, ADR, review, phase plan.
```

## Where to find what

| Question | Look at |
|----------|---------|
| What phase are we in? What can I do now? | STATUS.md |
| What does phase N include? | phases/PHASE<N>_*.md |
| Big picture / why the product exists | vision/VISION.md |
| Is X allowed? | CONSTRAINTS.md |
| Why was X built like this? | decisions/ |
| What should I work on? | tasks/BOARD.md → tasks/backlog/ |
| Who owns which folder? | team/ROSTER.md |
| What did the last agent do? | reports/daily/ (latest HANDOFF) |
| Found a bug | reports/issues/ |
| Saudi HR terms (GOSI, Mudad…) | knowledge/glossary.md |

## Language
- Workspace markdown: English or Arabic.
- Code, comments, logs, commits: English only.
