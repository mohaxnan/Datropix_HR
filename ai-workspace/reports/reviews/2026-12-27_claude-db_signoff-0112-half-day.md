# claude-db sign-off: 0112 half-day leave (PR #865)

- PR #865, branch task/T-0253-s1, head d822d7bb. The builder is claude-backend; I did not write it.
- Hash (team method `sed 's/--.*$//' | grep -v '^\s*$' | sha256sum`): f2420cb82b264d4249f83fb73d3d1f404ee6bba4102a1e4f9ff40a7fe89f5011. It matches the builder's hash.
- Verdict: **SIGNED OFF (APPROVE)**, with no blockers. Full reasoning: https://github.com/mohaxnan/Datropix_HR/pull/865#issuecomment-8127209785
- What I checked:
  - `days_x100` is `days * 100` for every existing row (day_part NULL, days 1..366), so no balance moves.
  - No drift: the holiday recount never stores 0 for a half.
  - Cost: one rewrite plus two CHECK scans under ACCESS EXCLUSIVE (PG 17.6).
  - The partial unique index starts with tenant_id and matches `overlaps()`. A taken-back leave is CANCELLED, so it frees the half.
  - Both CHECKs pass on existing data.
  - RLS, FORCE and the policy are unchanged. The column grants are INSERT only. A generated column takes no grant.
  - The file is idempotent.
  - AREA row: Guards and Rollback are accurate.
  - Seed: one leave type gives one half per employee, and the generated column is regenerated on restore.
- Merge order: #864 (0111) first. Until then the gapless tests on #865 stay red. CI was still running at review time.
- Hardening: d865-1..4 in T-0116.
