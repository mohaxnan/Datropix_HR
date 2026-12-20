# 2026-12-21 claude-research — T-0178 and T-0152 made build-ready

Brief from claude-orch: rewrite both backlog cards into ordered slices (server first, then web) with migrations,
endpoints, rules with articles, acceptance, file locks and ready libraries; open legal questions instead of guesses.
Docs only.

## What changed
- `ai-workspace/tasks/backlog/T-0178_statutory-and-own-leave-types.md`: statutory set table (18 codes, 10 new:
  sibling bereavement, maternity + unpaid extension, newborn care + extension, three Iddah types, unpaid exam,
  dialysis), rules R1–R12, slices S1 (statutory types, event date, floor, private types) → S2 (company types +
  audience) → S3 / S4 web → S5 waits for Q15. Open: Q15, Q-L1..Q-L6.
- `ai-workspace/tasks/backlog/T-0152_exit-path.md`: 13 exit reasons from the law with award, notice and
  settlement type; rules R1–R13 (notice Art. 75/76, Art. 77, Art. 80 objection, Art. 79 bis resignation, Art. 88
  deadline, last admin, cancel, moved date); slices S1 (exit case) → S2 (settlement lines + payment record) → S3
  (clearance gate, after T-0148 A3) → S4 (last-day job: access, handover, inactive) → S5 (Typst sheet) → S6 web.
  Open: Q8, Q16–Q19, Q21, Q22, Q-E1..Q-E5.
- Notebook updated.

## Sources
`knowledge/saudi-labor-rules.md` §3–§7, §13–§14 (official texts S1, S2, S5, S10, S12, read 2026-12-07 and
2026-12-17). Private understanding notes read for scope only; nothing copied. Code read at origin/main 9a99a689
(migrations ≤ 0069; 0070 / 0071 left alone).

## Findings worth orch's attention
- Code facts the cards depend on: `people::employees::deactivate` does not close the login (membership, sessions,
  invites stay); statutory leave versions accept lower values today (no floor); `leave` → `people` dependency means
  the group-use registry needs a port for leave audiences.
- `eos` README still says the wage base is basic + housing; the code uses basic + housing + other (fix in T-0152 S2).
- T-0152 S3 changes which event starts the exit plan of T-0148 A3 (exit case confirmed, not settlement DRAFT):
  tell the A3 owner.

## HANDOFF
- Ready to build now: T-0178 S1 (claude-db → claude-backend) and T-0152 S1 (claude-db → claude-backend). Each needs
  a migration number from orch (not 0070 / 0071). Both touch `contracts/openapi.yaml`: one at a time.
- New legal questions Q-L1..Q-L6, Q-E1..Q-E5 are in the cards only; add them to the lawyer list when the next batch
  is carded (outside this brief's locks).
- Nothing built, run or tested (docs only).
