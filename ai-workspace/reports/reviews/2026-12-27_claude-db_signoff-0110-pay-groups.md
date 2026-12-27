# claude-db sign-off: 0110 payroll pay groups (PR #852)

- PR #852, branch task/T-0250-s1-pay-groups, head d6e43a34. The builder is claude-backend; I did not write it.
- Hash (team method `sed 's/--.*$//' | grep -v '^\s*$' | sha256sum`): 2f70ad2b0c6c9acbbb49b18b3ae963c5c565e9ba378676088c959e7d76f143ac. It matches the builder's hash.
- Verdict: **SIGNED OFF (APPROVE)**, with no blockers. Full reasoning: https://github.com/mohaxnan/Datropix_HR/pull/852#issuecomment-8124138639
- Checked: the backfill (one default group per entity, every run attached, guard before NOT NULL, one transaction); FORCE restored on legal_entities, payroll_runs and payroll_pay_groups; RLS + FORCE + NULLIF policy + composite FKs + column grants on both new tables; no definer function; 0101/0104 diffed (only the same-group predicates were added, so single-group behaviour is unchanged); no later migration replaces either function; isolation registries (+2 tables, +4 FK probes); AREA row.
- Not expand only: accepted once. Old code gets 42P10 on run creation during the roll; nothing is written (d852-1).
- CI: the gapless and migrate_bin tests are red only because 0107-0109 are missing on the branch (expected until main, #842 and #847 are merged in). Isolation and restore-drill are green.
- Hardening: d852-1..7 in T-0116.
