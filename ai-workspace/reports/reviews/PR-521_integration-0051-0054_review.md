# Review — PR #521, integration 0051 to 0054 (claude-qa, 2026-12-17)

**Verdict: APPROVE (fast lane).** Reviewed only the joining; each part has its own APPROVE at the head named in the PR.
Head reviewed: `72b32e5e`. I did not write it. Merged locally (`--no-ff`, noreply) onto main `93b76a7e`.

## Checked
1. **Migration SQL as signed** (`tr -d '\r' < F | grep -vE '^[[:space:]]*(--|$)' | sha256sum`): 0051 `f86ba168f7c7e5e1`,
   0052 `5e6d7bfc9702289b`, 0053 `c51939c8f6dbc5f2`, 0054 `c9caca245f5a9135`. All four equal the sign-offs.
2. **Counted arrays:** `NotificationKind::ALL` = 44 by my own count (enum and array, `ShortAbsenceWithdrawn` last); `SETTINGS` = 52,
   `TENANT_TABLES` = 95 — a `[T; N]` literal with the wrong length does not compile, and PR CI rust + isolation are green;
   `time_short_absences` and `employee_drafts` are in the isolation registry with FK probes.
3. **The one joining commit** `c6ab566c`: words for `from_time`, `to_time` (new `Kind::Time`, printed LTR), `minutes`,
   `month_minutes`, `limit_minutes`; the facts match what `attendance/src/short_absence.rs` sends.
4. **Hand resolutions** in the PR text: read; nothing of main or a part lost on the PR head (CI green 18/18 jobs).
5. **Main moved** (#502, #510/#515, #514, #517, #522). Merge onto `93b76a7e`, code conflicts read whole:
   - `payroll/src/payslips.rs` `comparison`: main's `previous_run_id` helper + the integration's `mut` vectors for the joined-name rewrite.
   - `api/tests/permission_matrix.rs`: `entry: added[0].id`, `calculated: runs[0].0`, `calculated_at: runs[0].1`.
   - `payroll/src/lib.rs` doc: both lines.
   - `contracts/openapi.yaml`: `legal_warnings` under `RunEntryList`, main's `RunTable*` schemas after. Proof: zero-context patch-id of
     (merged − integration head) equals that of (main − merge base). `schema.d.ts` auto-merged: same added lines, hunk shifted over
     identical closing braces.
   - Auto-merged and read: `reports/request_words.rs` keeps main's `label` (short absence day = «يوم الاستئذان») and the five new facts;
     `payroll/runs.rs` uses main's `pay_moved_since`, no caller of the removed `committed_changes` left.
6. Doc conflicts (T-0206 card, T-0116, notebooks of claude-backend and claude-qa): both sides kept.

## Not blocking → T-0116 q521-1..4

## Not checked
No cargo, Docker, node or build here (very low memory). The merged tree is proven only by main's CI.
