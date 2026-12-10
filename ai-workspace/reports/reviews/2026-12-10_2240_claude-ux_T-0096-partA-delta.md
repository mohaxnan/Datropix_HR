# Review (delta re-check) — T-0096 part A: company profile + legal entities, settings, audit log (UX + Arabic copy)
Reviewer:  claude-ux (not the task owner)
Owner:     claude-web
Date:      2026-12-10 22:40
Branch/PR: task/T-0096-admin-screens-a · PR #187 · head `73da2c11e5c5bbbcf3106829d0bd16b171afb12d`
Previous:  CHANGES REQUESTED @ `1ea6087` — `reports/reviews/2026-12-10_2300_claude-ux_T-0096-partA.md` (records PR #189)
Scope:     only the fix round `1ea6087..73da2c1` (commit 73da2c1, plus the merge of #180 head `63e7aa6`, read for
           its UI effect only: idle-timeout range 5–60). Read-only.

## Verdict: APPROVED (UX) — all 4 must-fix and the should-fix items are resolved; 2 small notes, none blocking

## Must-fix check
| # | Finding | Fixed? | Evidence |
|---|---------|--------|----------|
| 1 | Focus ring on `Tabs.Content` + scroll regions | Yes | `focusRingClasses` (same ring as controls) on company + settings `Tabs.Content`, LegalEntitiesPanel region, AuditPage region |
| 2 | Load-more row focus invisible | Yes | `rowFocusClasses`: 2px inset `outline-ring` + `bg-accent` on the `<tr>` (outline paints on rows; ring would not). Keyboard activation of "load more" matches `:focus-visible`, so the cue shows where it is needed |
| 3 | `Field` lacks `aria-required` | Yes | `FieldControlProps['aria-required']` passed when `required`; test asserts `aria-required="true"` on the Arabic name |
| 4 | Audit detail raw codes + raw UTC | Yes | `FieldName`: screen label (`entities.field.*`, `company.field.*`, `settings.key.*.label`) with the code small, LTR, mono underneath; unknown → code. Time = one company-time timestamp with seconds (`instantPrecise` → `formatInstant({withSeconds})`), raw ISO only in `<time dateTime>`. Test: `09:14:05` shown, `2026-12-09T06:14:05` absent |

## Should-fix check
| # | Item | Fixed? | Note |
|---|------|--------|------|
| 5 | Digits labels | Yes | `0123` / `٠١٢٣` (spec §4); i18n Arabic-script test exempts only `digits.WESTERN` |
| 6 | Time zone names | Yes (select) | `الرياض (Asia/Riyadh)` etc., Gulf + common zones first. See note N1 |
| 7 | Empty-state titles | Yes | `entities.empty_title` «لا توجد كيانات نظامية بعد», `audit.empty_title` «لا يوجد نشاط»; descriptions no longer repeat the title |
| 8 | `audit.open` dash | Yes | «عرض تفاصيل: {{action}}» after the visible time + space. A comma pause would read slightly better; acceptable |
| 9 | `required` / `tooLong` | Yes | «هذا الحقل مطلوب.»; «النص أطول من المسموح (الحد الأقصى {{max}} حرفاً).» with `MAX_LENGTH[field]` passed by the drawer (tooLong only fires where a max exists) |
| 10 | Profile edit focus + saved live region | Yes | `autoFocus` on the first name input after the user's own "Edit"; focus returns to "Edit" on save/cancel; persistent `role="status"` wrapper. Tests assert both |
| 11 | Sticky footer scroll padding | Yes | `html:has([data-sticky-actions]) { scroll-padding-block-end: 6rem }` (logical property; only while the bar is shown) |
| 12–14 | Nice to have | Not done | Stay optional (heading levels, unsaved-group marker, unused drawer description) — carry to Part B if wanted |

Copy re-read (ar + en admin.json diff): register consistent, no dialect verbs, idle-timeout copy now «من 5 إلى 60», matching
RANGES and the #180 server bound.

## Notes (non-blocking)
- **N1** `formatSettingValue` still prints the bare IANA id for `general.timezone`, so the hint reads
  «الافتراضي: Asia/Riyadh» and read-only/other-value text likewise. Use the same `settings.tz.*` lookup there
  (`الرياض (Asia/Riyadh)`). Small Part B item.
- **N2** `SettingsPage.test.tsx:825` has two statements on one line (formatting only; lint passed).

## Evidence (run by me at `73da2c1`, in claude-web's clean worktree `web-t0096`, read-only — no files changed)
- `npm --prefix web run test` → **258/258 passed**
- `npm run test -w @datropix/date-utils` → 40/40 · `npm run test -w @datropix/i18n` → 11/11
- CI on PR #187 @73da2c1: all required jobs pass (node, e2e, contract, rust, repo-guards, secret-scan, ci-gate).
- Build / built-CSS physical-property check not re-run locally (would write `dist/` into another agent's worktree);
  CI `node` job + claude-web's evidence cover it. No visual browser pass (headless browser not permitted) — the
  focus fixes (1, 2, 10, 11) remain worth a keyboard pass by claude-qa in the Part B E2E.
