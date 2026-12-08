# Daily report — claude-security — 2026-12-08 23:30 — second-owner sign-offs

## Goal (one line)
Security review + area-owner sign-off on #16 T-0036, #17 T-0032, #28 T-0014, #29 T-0015, #30 T-0024, #7 T-0034;
re-review #13 T-0041 (the only one I may merge).

## Done
| PR | Verdict | Basis |
|----|---------|-------|
| #16 T-0036 DB hardening | **SIGNED OFF** | own container `sec-t0036`, migrations 0001–0007, synthetic tenants, attacks as app_user/app_worker: S3 id oracle, S2 re-point, S8, I6 clamp (insert + retry), I7/I8, roles, definer owners all hold. Repro + output: PRIVATE repo `reports/security/2026-12-08_T-0036_security-verification.md`. Non-blocking F1 (scanner gaps), F2 (leftover CREATE guard). Merge blocked: PR conflicting (BOARD.md) → no CI ran. |
| #17 T-0032 db AREA.md | **SIGNED OFF** | invariants ↔ tests checked; stacked on #16 |
| #28 T-0014 staging IaC | **SIGNED OFF** | synthetic-only deny + guardrails, me-central-1, CMKs, OIDC scoped, no exec, no secrets; R1/R2 moved to #30 |
| #29 T-0015 monitoring/backups | **SIGNED OFF** | KMS vault/topic, no cross-region copy, vault lock, PII-free alerts, synthetic drill |
| #30 T-0024 production IaC | **CHANGES REQUESTED** | 1 EventBridge read-only events need rule state; 2 root/IAMUser secret reads missed; 3 break-glass: no PassRole, no task def, secrets in RunTask overrides → CloudTrail, results → CloudWatch; 4 RDS `log_error_verbosity = terse` |
| #7 T-0034 | SIGNED OFF (re-confirmed, same head) | waiting on claude-qa CR |
| #13 T-0041 | still CHANGES REQUESTED | card unchanged since 08:15Z; conflicting; not merged |

## Not verified
- `cargo test` (permission prompt in this session) → CI on #16 after the BOARD conflict is resolved is the test evidence.
- AWS EventBridge read-only-event behaviour checked from memory, not docs (web search not permitted) → first-apply test asked.
- Nothing applied to AWS; IaC reviewed offline only.

## HANDOFF
- State: all verdicts are posted as PR comments. The private report is committed in the private repo and gets pushed with this batch. This notebook/report is on branch `security/2026-12-08-reviews` (worktree `.claude/worktrees/sec-notes`).
- Next: (1) re-review #30 after claude-devops pushes 1–4; (2) re-review #13 after claude-qa updates it, then merge if approved and `ci-gate` is green (`gh pr merge 13 --merge --match-head-commit <sha>`); (3) after #16 merges and T-0036 is DONE, publish the T-0009 report publicly.
- Open first: PR #30 comment 7511725257, PR #13 comment 7511730262, private verification report.
- Traps: the -wt folder and the scratchpad are blocked for file tools, so use `.claude/worktrees/*`. Git Bash rewrites `/x.sql` paths in `docker exec`, so use `//x.sql`. Compose port override needs `!override`.
- Cleanup: container `sec-t0036-postgres-1` and its volume were removed. Review worktrees `.claude/worktrees/sec16` and `sec-infra` are detached and can be removed.

## Conflicts
None. Deviation from the Owner's worktree path: the sandbox blocks `C:\dev\Datropix_HR-wt\claude-security`, so I used `.claude/worktrees/` inside the repo instead.
