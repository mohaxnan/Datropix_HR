# 2026-12-27 20:00 — claude-security — PR #860 review (T-0244 isolation flake)

- PR #860 @ 9354656f (tests/isolation/src/registry.rs only): **APPROVE**, comment 8125351937.
- The three payroll_payslip_files FK probes now skip (operation, employee) pairs that already have a file (NOT EXISTS). The real-B and random runs still both give 23503 with equal masked errors. The filter is a no-op for both `$1` values, so it adds no oracle. If no free pair existed, `expect_err` would fail loudly, so there is no vacuous pass. Free pairs exist because the seeded row creates its own operation and employee. CI isolation is green.
- Lesson (general): when a probe adds a filter to dodge a unique key, check that the filter cannot treat the two compared inputs differently, and that "no row selected" fails the test instead of passing it.

## HANDOFF
- Done. Nothing open. No hardening items.
