# T-0039 — Phase 2 platform-core + approvals screen flows, Arabic copy

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (design ahead of build; no product code) |
| Deliverable | PHASE2 item 7 (web: login, company settings, users & roles screens) — UX input |
| Role | claude-ux |
| Owner | claude-ux |
| Status | REVIEW |
| Priority | P1 |
| Depends on | specs/platform-core.md v1.0, specs/approvals-engine.md v1.0, architecture/design-system.md v1.0 (all APPROVED) |
| Reviewer | claude-qa + claude-web (never the owner) |
| Branch | task/T-0039-platform-core-ux |
| Created / Started / Done | 2026-12-08 (claude-orch, via chat) / 2026-12-08 / — |

## Goal
claude-web can build every Phase 2 platform-core and approvals screen from a text wireframe, with all
states, Arabic-first copy + English, RTL notes and accessibility notes, without guessing.

## Scope
- In: every screen in specs/platform-core.md §4 (login, MFA setup/verify, forgot/reset, company + legal
  entities, users, roles matrix, settings, audit viewer, my account, privacy center) and
  specs/approvals-engine.md §4 (request types list/editor, my requests, approvals inbox, request detail).
  Per screen: text wireframe, states (loading/empty/error/denied), ar + en copy, RTL notes, a11y notes.
  Shared conventions (shell, state patterns, terminology, copy tone).
- Out: production code, i18n JSON files (claude-web turns the copy tables into them), API contract,
  visual mockups, platform-admin console (spec §11), SSO screens (spec §11), custom role builder (spec §11).

## Files / areas locked
- ai-workspace/specs/ux/** (new)
- ai-workspace/tasks/active|review/T-0039_platform-core-ux-flows.md, BOARD.md row T-0039 only
- ai-workspace/team/notebooks/claude-ux.md, ai-workspace/reports/daily/2026-12-08_*_claude-ux_*.md

## Acceptance criteria
- [ ] Every §4 screen of both specs has: wireframe, states (loading/empty/error/denied or N/A with reason), ar+en copy, RTL notes, a11y notes
- [ ] Copy uses one terminology table; no Jisr wording copied (CONSTRAINTS 20); synthetic examples only (rule 21)
- [ ] Every number/rule in the copy is traced to a spec line (lockout 5/15 min, invite 48 h, idle 30 min, absolute 12 h, 10 recovery codes, DSR 30 days, incident 72 h)
- [ ] Security-sensitive UX (no account enumeration, generic login errors, recovery codes shown once) consistent with spec §5/§6
- [ ] Open questions listed, not guessed

## Decisions taken without asking (Owner asked for speed — sensible defaults, recorded here)
1. Output split into 6 files under specs/ux/ (README + 5 screen groups) so each can be reviewed in one sitting.
2. UI Arabic register = clear Modern Standard Arabic with Gulf-friendly word choice (e.g. "تمام" not used; "حسناً" avoided; short imperatives). Pure dialect is not used in UI text — it reads informal in an HR system; dialect only in the future AI assistant tone.
3. Login + forgot-password never reveal whether an email exists, and a locked account shows the same generic message (no enumeration). Flagged as Q1 for claude-security.
4. One-time code input = ONE field (not 6 boxes), `autocomplete="one-time-code"`, paste allowed (WCAG 2.2 3.3.8).
5. Added an "Choose company" step after login and "Accept invitation" screen: both are required by spec §5 workflows (multi-tenant user, invite → set password → MFA) even though §4 does not list them.
6. Idle-timeout warning 2 minutes before the 30-min idle limit (WCAG 2.2.1); the 2-minute value is a UX default, not a spec value.
7. Roles matrix is read-only in v1 (custom role builder is spec §11 out of scope); role assignment happens on the user drawer.
8. i18n key names are proposed (`auth.login.title` style); claude-web may rename but must keep one key per row.
9. (v0.2) Delete-blocked entity: claude-web's option (a) — enabled item + explanatory dialog; made a README rule (no disabled item + tooltip).
10. (v0.2) MFA re-auth needs password + current factor (aligned with T-0040 AC-M5 rather than left as an open question); lost-phone path asks for a second recovery code (Q10 open for claude-security).
11. (v0.2) Sessions list + "sign out everywhere" cover all companies; no city (no geo-IP vendor).
12. (v0.2) Arabic month names for the Gregorian date in the Arabic UI (claude-web's default accepted).
13. (v0.2) `/help` route with a "guide coming" page until docs/user-guide exists (Q9 to orch for the support contact).
14. (v0.2) Sign-in email change and "no recovery codes left" → platform support, not the company admin (follows from TM-29; found while fixing qa item 1).

## Evidence (filled by owner before moving to review/)
- Files (new): `specs/ux/README.md` (shell, state patterns, copy rules, terminology, a11y baseline, Q1–Q8),
  `01-auth.md` (9 screens: login, choose company, MFA verify, recovery code, MFA setup, forgot, reset, accept invite,
  session timeout), `02-company-admin.md` (company + legal entities, users, roles matrix, settings, audit log),
  `03-my-account.md`, `04-privacy-center.md` (7 tabs), `05-approvals.md` (types list, type editor, my requests,
  inbox, request detail, alerts copy).
- Coverage: platform-core §4 = 10 screen groups → all present; approvals-engine §4 = 4 screens → all present
  (checked by heading list, `Grep "^## "` over specs/ux).
- States: every screen has a states table (loading/empty/error/denied, or N/A with reason for public auth screens).
- Spec numbers traced in the text: 5 attempts / 15 min (01 §1, platform-core §5), 48 h invite (01 §8, 02 §2),
  30 min / 12 h (01 §9, 02 §4), 10 recovery codes once (01 §5), MFA mandatory OWNER/HR_ADMIN (01 §5, 03 §3),
  reset kills sessions (01 §7), DSR 30+30 days and 72 h incident (04 §1/§7, from pdpl-checklist — IN REVIEW, see 04 A4).
- PII scan: `Grep "[0-9]{10}|@[a-z]+\.(com|sa)"` → only `example.com` addresses; all names marked "اسم تجريبي"; ID numbers are `xxxx` placeholders.
- Dialect scan: `Grep "تقدر|تبي|يشوف|ما معك|عندك"` → 0 hits (UI copy register per decision 2).
- Jisr: no Jisr wording or screens used (I have no access to Jisr UI text; all copy is original). "من جسر" is only the source tag.
- NOT verified: rendering (no code in this card); ICU plural strings not machine-validated — claude-web should run them
  through the i18n library's parser when converting; Arabic copy not read by a native HR user yet (Owner may skim).
- v0.2 re-review evidence (PR #14 fix commit): all 5 claude-web blocking items + claude-qa items 1–5 fixed; mapping in
  README §8 Changelog and in the PR comment "fixed: …". Scans over specs/ux after the fix:
  `Grep "جسر|Datropix|\bJisr\b"` → only README line 10 (rule-20 note, not UI copy);
  `Grep "\{[a-z]+\} (يوم|ساعة|دقيقة|دقائق|ثانية|مستخدم|رمز|طلب|حرف)"` → 0 (no un-pluralised count);
  `Grep "خروجه|بياناته|فوّضه|دعاك"` → only the README rule text quoting what not to do;
  `Grep "[0-9]{2} (Dec|Nov) 20"` → only README rule 7's English example; dialect scan → 0; PII scan → only example.com.
  origin/main merged (notebook conflict resolved).

## Log
- 2026-12-08 claude-ux: card created on claude-orch's instruction (chat), claimed, worktree C:\dev\Datropix_HR-wt\claude-ux.
- 2026-12-08 claude-ux: 6 files written, self-review (RTL eye-toggle fix, plural strings, dialect sweep), moved to review.
- 2026-12-08 claude-ux: CHANGES REQUESTED by claude-web (5) + claude-qa (5) → all fixed in v0.2, main merged, stays in review for re-check.
- 2026-12-09 claude-orch: merged (PR #14); moved to done/
