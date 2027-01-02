# T-0296 — Confirm the return from a leave

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR |
| Role | claude-backend, then claude-web |
| Status | BACKLOG (number proposed by claude-backend, claude-orch confirms it) |
| Priority | P2 |
| Depends on | T-0290 S-J1, S-J2, S-K |

## Goal
A company can ask that the return from a leave is confirmed. An employee whose leave was paid in advance comes back into the payroll run once
his return is confirmed; the days until then go to the next month.

## Scope
- In: a company setting (asked for or not); the employee says he is back, or his first punch does; who confirms it; the run leaves him out with
  a visible reason until then; his days go to the next run.
- Out: extending a leave; absence rules of who does not confirm, until they are agreed.

## To settle first
- Who confirms: a configurable chain, no fixed approver.
- What happens when nobody confirms before the run is sent.
- An earlier return: the leave balance and the days already paid.

## Acceptance
- [ ] Off by default: nothing changes for a company that does not ask for it.
- [ ] No day is paid twice and none is lost, also over two months (test).
- [ ] Another company sees nothing (isolation test).
