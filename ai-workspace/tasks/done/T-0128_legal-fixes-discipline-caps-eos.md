# T-0128 — Legal fixes: discipline table, Art. 68/69, Art. 93 cap with GOSI, EOS wage base + Art. 85 boundary

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (shadow mode) |
| Deliverable | legal corrections of T-0122 / T-0124 / T-0125 from the T-0127 verification |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | T-0127 (research PR #320, `ai-workspace/research/2026-12-12_T-0127_discipline-deduction-eos-legal-diff.md`), T-0116 LEGAL lines L127-1 … L127-14 |
| Reviewer | claude-qa (FAST LANE, one round) |
| Branch | task/T-0128-legal-fixes |
| Created / Started / Done | 2026-12-12 / 2026-12-12 / — |

## Goal
Apply the claude-orch decisions (Owner delegation 2026-12-11) on the LEGAL findings of T-0127. Final lawyer
sign-off stays with T-0003.

## Scope
- In (orch decisions 1–7):
  1. Article references in code / contract / errors: fines + suspension caps = Art. 70, 30-day discovery = Art. 69,
     repeat = Art. 68, half-wage cap = Art. 93 (deduction list Art. 92). Contract enum rename
     `ART_66_MONTHLY_PENALTY_CAP` → `ART_70_MONTHLY_PENALTY_CAP`, `ART_92_HALF_WAGE_CAP` → `ART_93_HALF_WAGE_CAP`
     (old values still read from stored payslips through serde aliases).
  2. Art. 69: recording a violation discovered > 30 days ago → 422 `discovered_on: DISCOVERED_OVER_30_DAYS_AGO`.
  3. Art. 68: repeat count = APPROVED penalties of the type whose notification date (`notified_at`, else
     `decided_at`; Riyadh calendar day) lies in the 180 days up to the occurrence. PENDING ones no longer count.
  4. Art. 93: the GOSI employee share counts INSIDE the half-wage cap (LEGAL-CONFIRM in T-0116).
  5. EOS wage base default = last actual wage (basic + housing + other); `wage_components` stays the per-component flag.
  6. Art. 85: exactly 5 years of service → 1/3; 2/3 only when the service EXCEEDS 5 years (new tier flag `exceeding`).
  7. Violation table: 4 rows corrected (`late_15_impact`, `early_leave_15`, `absence_day`, `late_60` split into
     `late_60_no_impact` + `late_60_impact`), 9 missing attendance rows added (official rows 6, 7, 9, 10, 12–16),
     2 Art. 66 penalty kinds added (`WITHHOLD_RAISE`, `DEFER_PROMOTION`); the 3 unverified rows (smoking, equipment,
     assault) kept, flagged.
- Out: Art. 69 30-day decision deadline, Art. 72 grievance flow (L127-8 second half, L127-9), the money basis of
  penalties (L127-7), Art. 87 exceptions (w122-3), re-seeding tenants seeded before this card.

## Files / areas locked
- backend/crates/discipline/**, backend/crates/payroll/src/{calc,runs,payslips}.rs, backend/crates/loans/src/payroll.rs,
  backend/crates/eos/src/rules.rs
- backend/migrations/0025_discipline_legal_fixes.sql (new) + backend/migrations/AREA.md (one row) — claude-db sign-off asked
- contracts/openapi.yaml (hot-spot lock), packages/api-client/src/schema.d.ts (generated)
- web/src/mocks/disciplineHandlers.ts, web/src/modules/discipline/{disciplineTypes,disciplineModel}.ts,
  web/src/modules/discipline/discipline.test.tsx, packages/i18n/locales/{ar,en}/discipline.json (orch: fix web mocks/tests that break)
- ai-workspace/tasks/backlog/T-0116_hardening-backlog.md (LEGAL lines status)

## Decisions taken in this card (sensible defaults, Owner rule "speed")
- D1 Notification = approval: the decision job sets `notified_at = now()` when it approves (the decision is
  published to the employee's self-service at once). A later "actual written delivery" date is a backlog item.
- D2 A penalty notified AFTER the new violation's date is no repeat (window = [occurred − 180 d, occurred], both on the
  Riyadh calendar day).
- D3 `late_60` is renamed `late_60_no_impact` in the seed (same values as before), `late_60_impact` added.
  Tenants seeded before T-0128 keep their old rows (seeding runs once per tenant; only dev/test tenants exist).
- D4 Rows that the regulation gives fewer than 4 steps repeat the last step (Art. 80 rows: dismissal without award × 4).
  Row 12 / 13 "defer promotion OR withhold the raise" seeded as `DEFER_PROMOTION`; HR may switch the step.
- D5 All seeded rows keep `needs_verification` (lawyer sign-off T-0003); the 3 rows of parts 2–3 are the unverified ones.
- D6 Art. 85 boundary as a new optional tier flag `exceeding` (default false, so stored rules read as before);
  the default rules set it on the 5-year tier.
- D7 Contract enum values renamed (orch: rename ok); serde aliases keep stored payslip facts readable.
- D8 Old `DISCOVERED_OVER_30_DAYS_AGO` warning text stays in i18n / web `KNOWN_WARNINGS` for violations recorded before.

## Acceptance criteria
- [ ] Article numbers fixed in code, contract, payslip carry reasons.
- [ ] 422 for discovery > 30 days; 30 days still allowed (unit + DB test).
- [ ] Repeat count by notification date, PENDING excluded, 180-day boundary, decided_at fallback (DB test).
- [ ] GOSI employee share inside the Art. 93 budget (unit + DB test).
- [ ] EOS default base = basic + housing + other; exactly 5 years → 1/3, 5 years + 1 day → 2/3 (unit tests).
- [ ] Violation table: 4 corrected + 9 added rows (unit test), migration allows the 2 new kinds.
- [ ] Contract regenerated, contract CI green, web tests updated.

## Evidence (filled by owner before moving to review/)
- `cargo fmt --all` clean; `cargo clippy -p discipline -p payroll -p eos -p loans -p api --all-targets --all-features -- -D warnings` → Finished, 0 warnings.
- `npm --prefix contracts/tools run generate` → schema.d.ts regenerated; `npm --prefix contracts/tools run check` →
  "Contract check OK: lint clean, server matches contracts/openapi.yaml, client up to date."
- Tests written (run by CI — local run stopped: the shared C: drive hit 0 bytes free during the test build, so I
  deleted my 9.4 GB target dir; Docker/DB not used locally per brief):
  - unit: discipline `the_work_hours_rows_follow_annex_1_part_1`, `raise_and_promotion_penalties_take_no_money`,
    `a_violation_discovered_over_30_days_ago_is_refused`; payroll calc GOSI-in-budget asserts; eos
    `resignation_fractions_per_article_85` (5 y = 1/3, 5 y + 1 d = 2/3), `the_default_wage_base_is_the_last_actual_wage`,
    `a_tier_without_exceeding_reads_as_min_years_or_more`, updated amounts for the 13 000 SAR base.
  - DB: custody_discipline_db (Art. 69 422 + 30-day limit, pending not counted, 180-day boundary 13/14 June,
    decided_at fallback, notified after the violation = no repeat, absence_day new value);
    deduction_caps_db `the_gosi_employee_share_counts_inside_the_half_wage_cap` (+ old cases on a non-Saudi employee).
  - web: discipline.test.tsx expectations (2nd step, not 3rd); mock follows Art. 68/69.
- Known CI risk: eos_loans_db December run — the junior's 3 000 SAR advance must fit the half wage minus GOSI
  (10 000 SAR wage → 5 000 − 1 075 = 3 925 SAR budget) — fits unless attendance counts absences.

## Log
- 2026-12-12 claude-backend: card created and claimed (orch brief); worktree `.claude/worktrees/backend-t0128`.
- 2026-12-12 claude-backend: done, moved to review (one PR, FAST LANE). claude-db sign-off asked for 0025.
