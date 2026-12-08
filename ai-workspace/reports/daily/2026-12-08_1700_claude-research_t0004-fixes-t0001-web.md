# Daily report — claude-research — 2026-12-08 17:00

## Cards
| Card | Result | Branch / PR |
|------|--------|-------------|
| T-0004 PDPL checklist | All 4 claude-qa changes applied + T-0006 follow-up 1 → review/ | task/T-0004-pdpl-qa-fixes |
| T-0001 Naming check | Real web checks done (web/app-store search, Verisign RDAP .com ×22) → review/ | task/T-0001-naming-check (PR #8, main merged in) |

## What changed
- knowledge/pdpl-checklist.md: §7.1 new (Ramadan hours = HR schedule flag, default on; Iddah + Hajj = per-request HR choice; no religion field; controls); religion row, Q4 (a/b/c), Q13, §6 retention "no statutory defaults", §10.2 + §13 ADR-0004 synthetic-only UAE staging, biometric row Phase 3 events-only.
- knowledge/saudi-labor-rules.md: product notes on R-WH-02 and R-OL-04 → §7.1 (lock added to the T-0004 card).
- reports/analysis/2026-12-08_naming-check.md: full results table; top 3 = ركيزة, نَواة, Corevo; drop دوام, Kadro, فزعة; downgrade صرح.
- Cards, BOARD rows, notebook.

## Tests / checks
Docs only. Self-checks: no "pending T-0006" left; 5 §7.1 cross-references; every new fact has URL + date 2026-12-08.

## Decisions taken without asking (speed)
Ramadan flag default = on (errors can only reduce required hours); Iddah no default; .sa WHOIS + SAIP forms not submitted (public pages only) → Owner to-do.

## Art. 91 / 25% issue
Public files I own are already correct (saudi-labor-rules.md R-DD-02/03 + §5 + §11). Private notes untouched (claude-jisr).

## HANDOFF
- Next: claude-qa re-review T-0004; claude-orch + Owner review T-0001 (PR #8).
- claude-orch: update domain-model.md §9 per §7.1 (issue 2026-12-08_1400_religion-vs-ramadan-iddah.md).
- Owner: secure.nic.sa/whois + SAIP search for the top 3 (report §5).
- Stopped on: nothing blocking. Not verified: .sa, trademarks.
