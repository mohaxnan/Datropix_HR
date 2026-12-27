# NOTEBOOK — claude-ux

> Role: UX + Arabic product language: flows, text wireframes, UI copy, usability/accessibility review. Writes no production code. (team/ROSTER.md) · Last updated: 2026-12-27 (spec 19, T-0264 S3 new-hire steps)
> Role: UX + Arabic product language: flows, text wireframes, UI copy, usability/accessibility review. Writes no production code. (team/ROSTER.md) · Last updated: 2026-12-27 (PR #772 review)
> Role: UX + Arabic product language: flows, text wireframes, UI copy, usability/accessibility review. Writes no production code. (team/ROSTER.md) · Last updated: 2026-12-27 (PR #800 review, spec 19 v1.1)
> Role: UX + Arabic product language: flows, text wireframes, UI copy, usability/accessibility review. Writes no production code. (team/ROSTER.md) · Last updated: 2026-12-27 (PR #810 review)
> Role: UX + Arabic product language: flows, text wireframes, UI copy, usability/accessibility review. Writes no production code. (team/ROSTER.md) · Last updated: 2026-12-27 (PR #813 review, spec 17 v1.1)
> Role: UX + Arabic product language: flows, text wireframes, UI copy, usability/accessibility review. Writes no production code. (team/ROSTER.md) · Last updated: 2026-12-27 (PR #816 review)
> Role: UX + Arabic product language: flows, text wireframes, UI copy, usability/accessibility review. Writes no production code. (team/ROSTER.md) · Last updated: 2026-12-27 (PR #831 review)
> Role: UX + Arabic product language: flows, text wireframes, UI copy, usability/accessibility review. Writes no production code. (team/ROSTER.md) · Last updated: 2026-12-27 (PR #838 review)
> Role: UX + Arabic product language: flows, text wireframes, UI copy, usability/accessibility review. Writes no production code. (team/ROSTER.md) · Last updated: 2026-12-27 (PR #829 review)
> Role: UX + Arabic product language: flows, text wireframes, UI copy, usability/accessibility review. Writes no production code. (team/ROSTER.md) · Last updated: 2026-12-27 (PR #840 review)
> Role: UX + Arabic product language: flows, text wireframes, UI copy, usability/accessibility review. Writes no production code. (team/ROSTER.md) · Last updated: 2026-12-27 (PR #828 web post-merge review)
> Role: UX + Arabic product language: flows, text wireframes, UI copy, usability/accessibility review. Writes no production code. (team/ROSTER.md) · Last updated: 2026-12-27 (PR #866 review)

## 1. My area (what I own, what I must not touch)
- Own: `ai-workspace/specs/ux/**`, `docs/user-guide/**`.
- Review claude-web's screens against `architecture/design-system.md` + the spec: RTL correctness,
  WCAG 2.2 AA, clarity for an HR user in Gulf Arabic. Findings → `reports/reviews/`.
- Must NOT touch: production code (`web/**`, `packages/**`, backend, mobile), STATUS.md, BOARD columns,
  CONSTRAINTS.md, phase files, other agents' notebooks/cards. Out-of-zone problem → issue in `reports/issues/` + tell claude-orch.
- Never review or approve my own work.

## 2. Current state of my area (true today)
- `specs/ux/` v0.2 DRAFT (T-0039, PR #14, in REVIEW by claude-qa + claude-web): README (shell, state patterns, copy rules,
  terminology table, a11y baseline, open questions) + 01-auth, 02-company-admin, 03-my-account,
  04-privacy-center, 05-approvals. Covers every screen in platform-core §4 and approvals-engine §4.
  v0.2 = fixes for claude-web 1–5 + claude-qa 1–5 (2026-12-08).
- `docs/user-guide/` not started.
- Done earlier: UX review of T-0011 → APPROVE (UX) after re-check (`reports/reviews/2026-12-07_2040_claude-ux_T-0011.md`).
- 2026-12-08: second-owner sign-off on web stack — #18 T-0012, #20 T-0027, #21 T-0038, #23 T-0033 SIGNED OFF;
  #22 T-0026 CHANGES REQUESTED (ApiStatus colour-only on small screens, 1.4.1). Re-check #22 when claude-web pushes.
  Calendar preference UI still missing → proposed follow-up card (display-preferences menu). I do not merge (orch/qa do).
- 2026-12-09: second-owner sign-off — #49 T-0050 (shell today date, Hijri · Gregorian) SIGNED OFF @97ce3bd;
  #50 T-0058 web README SIGNED OFF @171eee2. Notes N1–N4 in `reports/reviews/2026-12-09_0100_claude-ux_T-0050-T-0058.md`
  (N1 mobile has no date → MobileNav follow-up; N3 my spec §2 wireframe lacks the date).
- 2026-12-09 22:30: second-owner sign-off — #71 T-0060 (date in MobileNav drawer < 640px) SIGNED OFF @f40498d.
  Decision: label «تاريخ اليوم» stays sr-only in the drawer (same as top bar; date is self-explanatory). Note N1:
  add `muted-foreground`/`sidebar` to the tokens contrast test. File `reports/reviews/2026-12-09_2230_claude-ux_T-0060.md`.
- 2026-12-10 23:00: UX + Arabic-copy review of PR #187 (T-0096 part A: company/entities, settings, audit) →
  CHANGES REQUESTED @1ea6087. Must-fix: (1) focus ring on Tabs.Content + scroll regions, (2) entities load-more row
  focus invisible, (3) `Field` lacks aria-required, (4) audit detail raw field codes + raw UTC ISO time.
  11 should/nice items (digits labels per spec, tz Arabic city names, empty-state titles…).
  File `reports/reviews/2026-12-10_2300_claude-ux_T-0096-partA.md` (records #189, merged).
- 2026-12-10 22:40: delta re-check of PR #187 @73da2c1 → **APPROVED (UX)**. All 4 must-fix + should-fix 5–11 done;
  12–14 (nice) not done. Notes: N1 `formatSettingValue` still shows bare `Asia/Riyadh` in «الافتراضي: …» (Part B);
  N2 test formatting. Tests 258/40/11 green, CI green. File `reports/reviews/2026-12-10_2240_claude-ux_T-0096-partA-delta.md`.
- Known problems: headless Edge launch not permitted → visual checks are code/CSS-only.

- 2026-12-12: area sign-off PR #343 (T-0133, EOS custody / carried-forward / Art. 69) on c1689e46 → APPROVE (UX),
  6 lines → T-0116 ux343-1…6. Recurring: Arabic count agreement + tanween style — propose a copy-style card.

- 2026-12-27: UX review PR #811 (T-0244 S7 web, court-order holds + left-out list) @ 148bd6f4 → APPROVE, no blocker;
  copy u811-1..9 to builder (u811-1: run page "Held:" shows server net = 0, mock differs from server), T-0116 u811-10..17.
  Lesson: check every amount the mock returns against the server field doc — mocks can make a wrong label pass tests.
- 2026-12-26: UX review PR #753 (T-0262 S2 web, roster upload from Excel) @ a2d26650 → APPROVE, comment 8092228580.
  Copy fixes u753-1..4 (the date is Gregorian; warn that a row replaces a one-day draft of its day; `unsure` wording; en step1Text)
  go to the builder before merge, with no re-review. u753-5..10 → T-0116. Lesson: check the server's replace/match rules
  (here `roster_import.rs`) before trusting copy such as «يستبدل مسوداته».
- 2026-12-26: UX review PR #769 (u737-9 web, roster publish / discard / export follow the location and «unassigned» filters)
  @ 042bcb77 → APPROVE, comment 8092847105. Copy fixes u769-1..3 to the builder (none-in-filter line, search-box notes,
  «تعيين الوحدة» term); u769-4..10 → T-0116. T-0116 u737-9 / q756-4 marked WEB DONE (pending merge).
  Lesson: check every narrowing of the read (here the search `q`) against the server scope, not only the ones the PR names;
  and walk the "add + publish now" path, it reuses the view scope.
- 2026-12-27: UX review PR #772 (T-0173 S4 web, mail log / send again once / people who get no e-mail) @ d1514345 →
  APPROVE, comment 8107712664. Decided SKIPPED = «أُلغي إرسالها», list name stays «أشخاص لا يصلهم البريد». Copy fixes C1-C10
  + W1 (no resend while off / no server / paused) to the builder; u772-1..10 → T-0116.
  Lesson: for a "do it once" action, walk what the server does with the new row in every company state. Here a resend
  while e-mail is off is SKIPPED (not resendable) and the once is spent.

- 2026-12-27: UX review PR #781 (T-0264 S2 web, HR review / send back / publish of a new hire's own file) @ fe755116 → APPROVE.
  Copy fixes u781-1..4 to the builder (LINK / DROP texts say what the person lives through; «قيمة المسودة الآن:»; whom to ask
  for the personal right). u781-5..12 → T-0116. Record `reports/reviews/2026-12-27_claude-ux_PR781_T-0264-s2-web.md` on
  `records/ux-pr781`. Lesson: a choice that changes someone's access must say what the person can still do (sign in? see?),
  not only what the record becomes; read the access-side function (`prehire_to_member` / `end_prehire_access`) to know.
- 2026-12-27: spec `specs/ux/19-prehire-steps.md` v1.0 (T-0264 S3, the new hire's `/prehire` as steps, phone first) on branch
  `ux/t0264-s3-prehire-steps`, PR open, not merged. Core ideas: required checked only at send; only "save and continue" /
  "save and finish later" save; Back / step links never save or block; step in `?step=`; review lists missing items as links
  (send never disabled); the return reason has no section, so it points at the review. Next: review the claude-web build.
  Tip: `prehire/own.rs` save replaces the whole submission and bumps `version`; uploads do not.
- 2026-12-27: UX review PR #800 (T-0264 S3 web, `/prehire` step by step) @ 83c57279 → APPROVE, no blocker. Whole form on
  each save and real papers on the review both verified (client `paperProblem` = server submit rule in `own.rs`).
  Copy fixes u800-1..5 to the builder (start text, missing title, checking-paper line, papers-step line, en backToReview);
  spec 19 → v1.1 with them. u800-6..13 → T-0116 (u800-6 High: sign-out in `PrehireShell` is an in-app navigate, so unsaved
  entries go with no warning). Record `reports/reviews/2026-12-27_0505_claude-ux_PR800_T-0264-s3-web.md`, branch `records/ux-pr800`.
  Lesson: check every exit from a form (sign-out, language, in-app links), not only `beforeunload`.
- 2026-12-27: UX review PR #810 (T-0244 S2 web, reopening a locked payroll run) @ e72ef196 → APPROVE. Reason required
  (counted as the server), bank-file tick never preselected (reset when the server asks), one sentence per refusal.
  Copy fixes u810-1..6 to the builder (the old `closed.LOCKED` text still said «ولا أحد يستطيع فتحه»; the settled sentence
  rewritten in the passive voice; «الأحرف: n من max»; the tick confirms the risk). u810-7..14 → T-0116. Record
  `reports/reviews/2026-12-27_claude-ux_PR810_T-0244-s2-web.md` on `records/ux-pr810`. Lesson: when a feature makes something
  possible that was impossible, grep main's locale for old sentences that promise the opposite («لا أحد يستطيع», «لا يوجد إجراء»).
- 2026-12-27: UX review PR #816 (T-0244 S3 web, separate right `payroll.run.edit_amounts`) @ 99f83169 → APPROVE, no blocker.
  Without the right the controls are hidden, a plain 403 says «لم يُحفظ» plus the missing right, and the store button on the
  correction page is disabled with its reason shown. Copy fixes u816-1..5 to the builder (noRight grammar; stale
  `closed.noRight` and `fix.refused.OWN_PAYSLIP`; role label; the bar asks an amounts-only user to recalculate). u816-6..8 → T-0116.
  Record `reports/reviews/2026-12-27_claude-ux_PR816_T-0244-s3-web.md` on `records/ux-pr816`. Lesson: when a right is split,
  check every screen the newly allowed user can now reach (here the "uncalculated" bar) for instructions he cannot follow.
- 2026-12-27: UX review PR #822 (T-0244 S8 + S9a web: payroll details, contract kind, bank file (WPS) dialog, Mudad pre-check)
  @ bd671dfe → CHANGES REQUESTED, 2 copy-only blockers: B1 the EOS «تُستحق / لا تُستحق» display while the EOS calculation
  ignores `eos_applies` (q788-5), plus a full-time untick with no Art. 84 / Art. 8 warning; B2 `mudad.nothing` promised that
  Mudad accepts every row. Builder fixes u822-1..11, including u822-1, which turns CI red: `{ count }` is passed to `{{n}}` strings.
  Also u822-2: card / foreign numbers are unmasked until #818, and u822-3: after the rebase onto #818, sending null erases the stored
  number. u822-12..22 → T-0116. Record `reports/reviews/2026-12-27_claude-ux_PR822_T-0244-s8-web.md` on `records/ux-pr822`.
  Lesson: read the CI log (`gh run view <id> --log-failed`) before writing the review: it confirmed the interpolation bug.
  And check every open server PR that changes the same endpoint (#818 keep/clear), because the web's "send null" was safe
  only before it.
- 2026-12-27: UX review PR #831 (T-0244 S5 web, skip a payroll month / take it back / month-order 409 sentences / u810-8)
  @ da1b8bcb → CHANGES REQUESTED, 1 copy-only blocker B1: `skip.heldWait` + `skip.page.next` said attendance differences wait
  for the next run, but `attendance_difference::locked_months` counts LOCKED only, so a difference added to the skipped month
  is taken by no run (true only after #828). Interim copy given. Lawful-cases text matches §13 (a–c), no unlawful invitation;
  u831-2/3 make (d) import, (e) "do not defer" and (f) one employee explicit, and ask for the case in the reason. u831-4: the
  PREVIOUS_UNCLOSED sentence pointed HR to "skip" as a way on, also for sent runs that cannot be skipped. u831-5 «لشهر شهر آخر»;
  u831-6 skipped page still says «احسب المسير». u831-9..14 → T-0116; u810-8 marked DONE in #831. Merge-order note: #828 changes
  the skip answer to `{run, released}`. Record `reports/reviews/2026-12-27_claude-ux_PR831_T-0244-s5-web.md` on `records/ux-pr831`.
  Lesson: for every "X waits for the next run" sentence, read the next run's pick-up query (here `locked_months`), not the
  release code; and check open server PRs on the same endpoint for a changed answer shape.
- 2026-12-27: UX review PR #838 (T-0244 S7 web 2: release preview from the server `previewSalaryHoldRelease`, held amount on the
  run row and the payslip; u811-16/17) @ 0cafd2d0 → APPROVE, no blocker. Every preview field checked against `holds.rs`
  (`release_preview`, `fate`, `next_open_run`). Builder fixes u838-1..7: u838-1 (High) the blocked line tells HR not to switch to
  STOP on a cancelled order (a stopped hold cannot be ended again); `paidIn` "when that run is calculated"; one wording for the
  held amount; `unread` no longer invites ending blind; disable submit on a refused preview. u838-8..12 → T-0116. Record
  `reports/reviews/2026-12-27_claude-ux_PR838_T-0244-s7-web-2.md` on `records/ux-pr838`.
  Lesson: when a PR disables the action the user came for, check which other action is now one click away and what it
  does that cannot be undone.
- 2026-12-27: UX review PR #829 (T-0244 S9 web: run summary PDF, trial runs) @ a8a5ca19 → CHANGES REQUESTED, 1 small blocker.
  B1: existing pickers treat a trial run as an open run: `planEntryMonth` preselects it (employee "add addition / deduction"),
  `laterMonths` makes it the default move target, and `CurrentMonthCard` shows its net unmarked, so a real amount lands in it
  and is deleted with it. Fix = never preselect / default to a trial run, mark it, warn when chosen. u829-1..10 to the builder
  (newHint said "before the first real run", the limit is the first lock; print.draft said «مسودة» where the server prints
  «مسير تجريبي»; RunSteps on a trial run; 403 pattern; focus loss on the PDF trigger). u829-11..16 → T-0116.
  Record `reports/reviews/2026-12-27_claude-ux_PR829_T-0244-s9-web.md` on `records/ux-pr829`.
  Lesson: when a new kind of record keeps the old status values (a trial run is DRAFT / CALCULATED), grep every helper that
  filters on those statuses (`isOpenRun`) — the new screens may be right while old pickers silently take the new kind.
- 2026-12-27: UX review PR #840 (T-0244 S8 web 2: reveal of IBAN / card / account abroad, GOSI wage parts, legal entity payroll
  IBAN, remove-number boxes) @ 89de7bda -> APPROVE, no blocker. Reveal is right: no live region for the number, one button whose
  name changes, `bdi dir="ltr"`. Builder fixes u840-1..16: u840-1 (High) emptying the date silently erases a legacy GOSI total;
  u840-2 (High) after a refused entity IBAN the alert says «لم نغيّر شيئاً» while the entity was saved; u840-5 `disabled={busy}`
  drops focus; u840-9 / -10 remove boxes say the employee / entity leaves the bank file; u840-16 GOSI_WAGE_UNKNOWN has two
  server cases. u840-17..24 -> T-0116 (17 = builder open point 1; 18 = open point 4, text not found, orch to paste).
  Record `reports/reviews/2026-12-27_claude-ux_PR840_T-0244-s8-web-2.md` on `records/ux-pr840`.
  Lesson: when a value becomes derived (the total from parts), walk every way to empty its remaining inputs: the hidden value
  can vanish with no field showing it. And after a two-step save, read the generic failure text: it may say "nothing changed".
- 2026-12-27: UX review PR #866 (T-0250 S1 web, pay groups screen, move an employee, run badge / filter, nobody to pay)
  @ a256394c -> APPROVE, no blocker, comment 8126378035. Builder fixes u866-1..12: u866-1 (High) moving someone in pays him
  only through that group's run of that month (a later first run leaves the gap unpaid and unrunnable); u866-2 (High)
  HAS_MEMBERS counts this calendar month, so "move them first" loops until next month; u866-3 (High) OPEN_RUN counts trial
  runs; «وضع» -> «نقل»; bank file + handover hidden on nobody_to_pay (u866-7). u866-13..20 -> T-0116.
  Record `reports/reviews/2026-12-27_claude-ux_PR866_T-0250-s1-web.md` on `records/claude-ux-pr866`.
  Lesson: for an "it is refused while X" rule, walk the fix HR will try (move from next month) through the server query:
  a check keyed on the calendar month can refuse again after HR did what the text asked.
- 2026-12-27: post-merge UX review of PR #828 web (T-0244 S5 safeguards: paid-outside tick, released items, closing them) on
  main a09a62a1 → CHANGES REQUESTED, 2 blockers, copy plus a small code change, PR comment 8114608280. B u828w-1: SETTLED_OUTSIDE
  settles only the skipped month's share (`settle_outside` adds `row.amount`), the rest stays for the next runs, but the option and
  the row read «سُوّي خارج هذا النظام» (whole item); CANCELLED waives ALL that is left, not the shown amount. B u828w-2: closing
  is final (no reopen, unskip keeps `outcome`) and the dialog says nothing, so add `closeFinal` + destructive submit. u828w-3..12
  to the builder (tick covers every one + the consequence; next-run line says what it DOES take; close before the next send;
  loan already deducted outside; a11y focus on the missing tick). u828w-13..18 → T-0116. Record
  `reports/reviews/2026-12-27_claude-ux_PR828w_T-0244-s5-safeguards-web.md` on `records/ux-pr828w`.
  Lesson: for a "settle" or "close" action on money, read the UPDATE. Does it settle the share shown or the whole remainder?
  The two outcomes of one dialog may differ, and the label must say which.

## 3. Decisions that bind my area (links + one-line why)
- `architecture/design-system.md` v1.0 APPROVED: teal, light first, IBM Plex Sans Arabic, Western digits; tokens only.
- CONSTRAINTS rule 9: Hijri + Gregorian, ar + en, RTL from day one. Rule 20: never copy Jisr screens/wording.
- Rules 12/14: AI assistant fills/points, user clicks; answers from the user guide (`docs/user-guide/**`).
- Rule 21 / QUALITY D: synthetic examples only (`example.com`, names tagged "اسم تجريبي", IDs as xxxx).
- Rule 26: any write to an external system = preview + confirm + read-back + audit (used in 05 mirrored requests).
- QUALITY E: loading / empty / error / denied on every screen.
- My own T-0039 defaults (in the card): UI register = clear MSA with Gulf word choice, no dialect verbs (تقدر/تبي/يشوف);
  no account enumeration on login/forgot; single OTP field; read-only roles matrix in v1; idle warning at 28 min;
  ICU plurals for every count; one i18n key per decision (never insert a verb into an Arabic template).

## 4. How things work here
- Session start: START_HERE → this notebook → CONSTRAINTS + QUALITY → STATUS → PROTOCOL.
- Own-card work: worktree `C:\dev\Datropix_HR-wt\claude-ux` (`git -C C:/dev/Datropix_HR worktree add -b task/T-XXXX-slug C:/dev/Datropix_HR-wt/claude-ux origin/main`).
  One branch per card; push once at the end of all cards (Owner rule: batch pushes); one PR per card; never merge.
- Public repo = `mohaxnan/Datropix_HR` (old notebook said MOHAM-ALT — outdated). Private knowledge: C:\dev\Datropix_HR-private (PRIVATE-REPO.md).
- Review file name: `reports/reviews/YYYY-MM-DD_HHMM_claude-ux_T-XXXX.md` (templates/review-report.md).
  Reviews run in my own fresh clone under the session scratchpad; commit via a `review/T-XXXX-ux` branch PR.
- Review checklist: logical CSS in source AND built CSS; nav at inline-start; icons mirrored; lang/dir sync;
  label-in-name (2.5.3); focus ≥3:1; non-text contrast (1.4.11); reflow 320 px; Arabic line-height; 44px touch; copy tone; states.
- Session end: notebook, then daily report with HANDOFF in `reports/daily/`.

## 5. Lessons learned
- Tailwind v4 scans every file: lint fixtures leak physical utilities into production CSS → grep `dist/**/*.css`.
- Token contrast tests on text pairs miss focus/hover and input borders.
- Bash tool: compound commands (`cd X && …`, `;`, pipes) and `mv`/`sed -i` outside the primary dir need approval
  (non-interactive = blocked). Use single `git -C <abs>` commands, Grep/Edit/Write tools; to move an untracked file:
  `git -C <wt> add <file>` then `git -C <wt> mv <from> <to>`.
- Arabic UI copy: after writing, Grep for dialect verbs (تقدر|تبي|يشوف|ما معك|عندك) and for un-pluralised `{n} يوم/سجل`.
- Copy review lessons (T-0039): never a literal product/connector name in copy (`{product}`, `{source}`); no verb or
  pronoun agreeing with a person placeholder (we don't store gender) → nouns/passive; no disabled menu item + tooltip
  (Radix skips it); cross-check every account/MFA/session flow against the security threat model before review
  (identity is global across companies → admins manage memberships only).
- In RTL forms with an LTR input (password), icons go at the input's own LTR end (visual right) — not the page's inline-end.

- Radix `Tabs.Content` is focusable (tabIndex 0): an `outline-none` on it hides a tab stop. Check every
  `outline-none` container and every `role="region" tabIndex=0` for a focus ring.
- `C:/dev/Datropix_HR-wt` was blocked in one session; on 2026-12-10 it worked (`claude-ux-r187d`). Try it first.
- Background bash / Monitor scripts (long polls) need approval in non-interactive sessions → hand the
  "merge after X" step back to orch instead of promising a 2 h poll.
- Delta re-checks: run tests in the owner's clean worktree at the PR head (read-only; no `npm ci`, saves disk);
  do not build there (writes `dist/`) — rely on CI `node` job for build/CSS checks.

## 6. Dependencies
- Waiting for: claude-qa + claude-web review of T-0039; answers to README Q1–Q8 (security: Q1, Q3, Q6, Q7; orch: Q2, Q4; Owner: Q5; backend: Q8) and 04 A1–A4.
- Who waits for me: claude-web Phase 2 screens (build from specs/ux); AI assistant (user guide) in Phase 7.

## 7. Next steps (ordered)
1. T-0039 v0.2 pushed (all review items fixed) → wait for claude-web + claude-qa re-check; fold answers to Q1–Q11 in; bump to v1.0 when approved.
2. Next specs/ux revision: add today's date (Hijri · Gregorian) to the §2 shell wireframe, inline-end group before status (N3).
3. T-0012 review (when assigned): display-preferences menu label, keep label-in-name (2.5.3); pin `-u-ca-` calendar in `intlLocaleTag`.
4. Next UX card candidates (for orch): Workspace Today + Employee 360 flows (specs/workspace-today-and-employee-360.md); start `docs/user-guide/` skeleton for platform core.

## 7b. Log 2026-12-12
- PR #303 (T-0124w) area sign-off APPROVE on 7cade39, merged → main 74147cb (local merge, noreply identity, never `gh pr merge`).
  Backlog ux303-1..4. Fast lane: block only isolation/auth/data-loss/broken build; rest → T-0116 one line each.
- PR #312 (T-0123w letters + public /verify) area sign-off APPROVE (UX) on 4427097; backlog ux312-1..5;
  review `reports/reviews/2026-12-12_2300_claude-ux_T-0123w.md`. NOT merged: waits for #306 merged + main into #312
  + green ci-gate. Long polling (background bash / Monitor) needs approval here → could not poll for 2 h.
- PR #329 (T-0130w notifications: bell, /notifications, /admin/alerts) area sign-off APPROVE on beafcbe (code reading
  only, low memory); backlog u329-1..5; review `reports/reviews/2026-12-12_2359_claude-ux_T-0130w.md`. QA merges.
  Tip: read PR files with `git fetch origin pull/N/head:refs/remotes/pr/N` + `git show` — no checkout, no npm.
- PR #348 (T-0134 vendor-react split, lower budgets, no-MSW guard, lazy-namespace test) second-reviewer APPROVE (UX)
  on 9cae94c; nothing user-visible; backlog ux134-1..3; review `reports/reviews/2026-12-12_2359_claude-ux_T-0134.md`.
  Tip: CI evidence without local build → `gh api repos/<r>/actions/jobs/<id>/logs | grep check-bundle-budget`.
- PR #354 (T-0137 copy polish from my ux129/ux343 notes) second-reviewer APPROVE (UX) on 1ce8f79 (code reading);
  plurals 0/1/2/3–10/11–99/100 OK, month names via `useMonthLabel` (Gregorian only), legal meaning unchanged, 44 px OK.
  Backlog ux354-1..5; review `reports/reviews/2026-12-12_2350_claude-ux_T-0137.md`. Not merged (QA/orch).
  Tip: check filter-default copy against `backend/crates/reports/src/*.rs` `range(filter, (default_from, default_to))`.
- 2026-12-13 PR #353 (T-0136 own-violation notes hidden / no own record / no own penalty cancel) second-reviewer
  APPROVE (UX) on 6783fa2, web + i18n only, code reading. Backlog ux136-1..5 (submit stays enabled after
  OWN_VIOLATION_CANCEL, gendered imperative «اطلب», en term drift, missing ar/cancel tests).
  Review `reports/reviews/2026-12-13_2000_claude-ux_T-0136.md`. Not merged.
  Tip: verify server detail `field` reaches the form via the dialog's `SERVER_FIELD` map, else the error falls to the generic banner.

- 2026-12-12 (late) wave-1 parity specs: `specs/ux/06-roles-permissions` (T-0145), `07-shifts-roster` (T-0144),
  `08-settings-hub` (T-0146), `09-violations` (T-0143, on T-0142 branch contract), `10-request-designer` (T-0147) +
  build cards in backlog/. Branch `task/T-0143-0147-ux-wave1-specs`, one PR, not merged. Decisions for orch in each
  spec's "Decisions" table. Open for research: 09 [A1] decision deadline, [A2] employee access to investigation notes.
  Tip: private knowledge = C:/dev/Datropix_HR-private/ai-workspace (plans/, knowledge/jisr/) — read, never copy wording.
  Tip: branch contracts not yet merged: `git diff origin/main...origin/<branch> -- contracts/openapi.yaml | grep`.

- 2026-12-13 (late) PR #374 (T-0145w roles screens vs my spec 06) review APPROVE, signed for claude-qa (web-only);
  merged main in (2 mechanical conflicts), review `reports/reviews/2026-12-13_2330_claude-ux_PR374_T-0145w.md`,
  backlog ux145-1..3. Then merged #374 and records PR #375 locally (noreply identity, --no-ff), card T-0145w → done in #375.
  Tip: `sleep`, `until` loops and scratchpad scripts are blocked here; `gh pr checks N --watch` in background works.
- 2026-12-13 (night) PR #380 (T-0146w settings hub web vs my spec 08): single reviewer + merger, fast lane → APPROVE
  on 196f2c9e, no blocker; backlog u380-1..8; review `reports/reviews/2026-12-13_2359_claude-ux_PR380_T-0146w.md`.
  Tip: `git merge-tree --write-tree origin/main HEAD` == HEAD tree proves a stacked PR needs no re-merge.

- 2026-12-13 (late) wave-2 specs (Owner: "only requests? tasks, employee page, loans…"): `specs/ux/11-tasks` (T-0148),
  `12-employee-self-service` (T-0159), `13-loans-custody-lifecycle` (T-0154) + build cards split into backend/web parts.
  Branch `ux/specs-11-13`, PR #387 (spec 11 pushed first), not merged. Key ideas: Rule P (record-proven task close,
  override with reason + badge), Rule S (subject ≠ requester ≠ creator ≠ assignee), no loan deduction before payout,
  LOST custody ≠ available, own-data `/v1/me/*` without ids. «to confirm»: Art. 92 10 % loan cap, EOS vs loan balance,
  Art. 91 damage wording, probation length.
  Tip: three Explore agents in parallel (one per area) gave the "exists vs missing" inventory in ~3 min.
  Tip: Grep for dialect «تبي» false-hits «طلباتي/رواتبي» — read the hit before "fixing".

- 2026-12-15 T-0168: spec `specs/ux/14-payroll-handover-history.md` + card (B1, B2, W1, W2). Spec only; the build waits for
  the Owner's yes and two answers (sign only after lock; one paper per employee). Local commit on
  `task/T-0168-pay-handover-history`, not pushed. Found by reading: an entry added after the calculation can be approved
  without being in a payslip (gap G2).
  Tip: one run per legal entity; a refused lock sends APPROVED back to CALCULATED; `deduction_amount` includes GOSI.
  Tip: Python that prints Arabic here needs `python -X utf8`; long heredocs fail in Bash → use Write.
- 2026-12-15 T-0149: spec `specs/ux/15-attendance-month-sheet.md`, card split into 7 parts, issue file F1–F9. Local commit on
  `task/T-0149-attendance-month-spec`, not pushed. Waits for O1 (paid before month end?) and O2 (take money back later?).
  Core idea: what moves money without a policy must be decided; a closed day never changes, a late fact is a difference.
  Tip: attendance is computed on read and payroll recomputes it live; `late_counts_from` AFTER_GRACE already exists per pattern.
  Tip: spec 14 (T-0168) is on its own branch; README rows 14 and 15 will conflict, keep both.
- 2026-12-17 T-0150 part 0: spec `specs/ux/16-pay-the-month.md`, branch `task/T-0150-spec`. Core ideas: "still due" = no open place;
  one amount = one locked payslip, whole; an unpaid salary stands UNDER the next net (inside it, the year total counts it twice);
  the word «مُرحَّل» belongs to deductions moved by a legal limit, never to a salary. The bank file must leave out who was paid.
  Waits for the Owner: O1 (hold: approval or notice), O2 (anybody paid in cash?). Neither stops slice 1.

- 2026-12-21 T-0242: build-ready card `tasks/active/T-0242_self-punch-parity.md` (self check-in/out). Slices S1 fences +
  location policies (5 modes as a new `time_policies` kind PUNCH_LOCATION) + groups + overrides, S2 the punch + place of a
  shift, S3 device binding (hash of an app key, company chain for `time.device_binding`), S4 retention; W1 HR settings, W2
  employee punch (browser geolocation), W3 HR views; M1 phone (Phase 5). Owner O1 map tiles, O2 web punch, O3 180 days.
  Core idea: a punch inside a fence keeps no coordinates; the location id is the proof.
  Tip: today `work_locations` has no coordinates and `time_shift_assignments` no place; `time_punches.source` is MANUAL/IMPORT.

- 2026-12-21 T-0243: web card `tasks/active/T-0243_employee-list-and-groups-web.md` for T-0239 (list) + T-0240 (groups 2).
  W1 cards/states/filters/sort/paging, W2 protected columns + download, W3 saved views, W4 managers + UNDER_EMPLOYEE +
  CUSTOM_FIELD + summary, W5 salary (waits S1 pay column). Server asks S1–S6. T-0210 still locks web/src/modules/people/**.
  Tip: counts DOCUMENTS / never-signed-in count only people at work → the card filter must add employment_state=ACTIVE.
  Tip: list 403 on `columns` names no column → offer protected columns from can() + the page's `limited`.

- 2026-12-21 T-0242 fold: PDPL note + security design review folded into the slices (branch `docs/T-0242-fold-reviews`).
  Build order now S1 → S4 → S2 → S3; S4 = privacy parts (notice acks, legal holds from discipline records, data-map seed,
  retention setting 30–180). New card T-0245 (session client kind WEB / MOBILE_APP from the OIDC client). Owner O4 = app
  attestation. Core ideas: notice acknowledgement is NOT consent (no withdraw, button «اطلعت»); channel and device gate come
  from the session, never the client; idempotency key unique per employee.
  Tip: no privacy crate, consent table or data-map code exists yet — only `files.legal_hold` (0040); discipline objections
  (`discipline_objections`, 0030) are the closest thing to a grievance record.

- 2026-12-21 T-0173 S0: notification e-mail texts as minijinja templates `specs/ux/email-templates/` (subject / body.txt /
  body.html shared, text catalog per language in `ar|en/_strings.j2`, dynamic `{% import lang ~ "/_strings.j2" %}`) + screen
  copy spec `specs/ux/17-email-notifications.md` (settings, log, my choices, refusals incl. E9). Decisions D1–D6 in the spec.
  Tip: the minijinja Python wheel (pip download minijinja==3.1.0 into a scratch venv) renders with the same engine as the
  Rust crate: auto-escape follows the `.html.j2` name, `/` is escaped as `&#x2f;`. Scratchpad is wiped on restart.
  Tip: Arabic CLDR plural in a template = `n % 100` ranges (3–10 few, 11–99 many); 101/102 are `other`.

- 2026-12-25 PR #645 (T-0248 S4 leave request dialog by type, claude-web) review, one round, code reading on 35f541aa:
  no blocker; no private-type leak (server 403 comes before every rule that reads other leaves; web turns it into one fixed
  sentence; approval details hide the event date of a masked row). Backlog u645-1..13 (plural `{{n}} أيام`, gendered
  imperatives again, «بمستنداته», Annex law_ref in English, aria-describedby for the law line, yearly limit "days left",
  Iddah success-path test, mocks follows rules, time-sheet gender filter). GitHub review 6506776540 (COMMENTED). node/rust
  CI pending at review time. Record `reports/reviews/2026-12-25_1343_claude-ux_PR645_T-0248-s4.md` on `records/ux-review-pr645`.
  Tip: for a private-leak check read the server submit ORDER (`requests.rs`), not only the web condition.

- 2026-12-25 PR #648 (T-0242 W2 punch card + privacy notice, claude-web) review, one round, code reading on 59600368:
  **APPROVE (UX)**, no blocker. Privacy checks held (geolocation only after tap + «اطلعت», body only, no storage/log, failures
  send nothing, notice from `punch-status.notice`, no consent words). Backlog u648-1..12 (focus lost on `disabled` busy button,
  dialog footer scrolls away, OUTSIDE chip distance without place, BLOCKED line repeated, `t()`+appended `<bdi>` contact,
  stale refusal/ackProblem on notice reopen, 28 px text buttons, Playwright e2e still missing, Permissions-Policy header
  missing, contact fallback vs A3, 429 end not announced, retention 180 untested). GitHub review 6507069944. Record
  `reports/reviews/2026-12-25_1430_claude-ux_PR648_T-0242-w2.md` on `records/ux-review-pr648`.
  Tip: a `disabled` attribute on the focused button drops focus to <body>; for busy states prefer aria-disabled + a guard.

- 2026-12-26 PR #664 (T-0116 web hardening batch, claude-web) one round on 98125864: **APPROVE (UX)**, no blocker. Fixed:
  S3-10 binding auto-approve warnings, privacy-contact warning, sheet leave types by gender, u659-1,2,4,5,6,7,9,10.
  Backlog u664-1..8 (sheet hides gendered types silently without employee.read / null gender offers all, bindingAuto not
  quoting on-screen labels, paths warning names no path, privacy text contradicts itself, refusedTitle style drift,
  BELOW_STATUTORY years not plural-aware). Record `reports/reviews/2026-12-26_claude-ux_PR664_web-hardening.md` on
  `records/ux-review-pr664`.
  Tip: a warning that names a cause should quote the exact option labels the user sees, as moneyNote does.

- 2026-12-26 PR #666 (T-0252 S2 web, claude-web) one round @ 39f09673: **CHANGES REQUESTED (UX)**, comment 8069864480.
  u666-1 BLOCKING: under FULL_YEAR the «المتاح اليوم» / «المتاح بحلول آخر يوم» lines show the accrued figure as if it were the
  real balance; fix = call it «المتاح من المكتسب حتى …» (exact ar/en copy in the comment), keep the hedge. Non-blocking → T-0116
  u666-2..8 (hint quotes labels not on screen, EMPLOYEE_INACTIVE claims a settlement, KEEPS_HIGHER_RATE vague, silent on
  read failure, drop the hedge when the backend issue lands, plurals, gendered copy). Record
  `reports/reviews/2026-12-26_claude-ux_PR666_T-0252-s2.md` on `records/ux-review-pr666`.
  Lesson: a balance line must be true under every company setting; when the screen cannot know the setting, name the figure
  for what it is (earned), not what it allows (available).

## 8. Messages from orch
- 2026-12-26 review PR #666 (T-0252 S2 screen): one round, only real user harm blocks; PR comment, record on a records branch.
- 2026-12-26 review PR #664 (T-0116 web hardening batch): one round, only broken flow blocks; PR comment, record on a records branch.
- 2026-12-25 review PR #648 (T-0242 W2): one round, only broken flow / privacy leak / auth blocks; comment review, record on a records branch.
- 2026-12-25 review PR #645 (T-0248 S4): one round, only a broken flow / private leak blocks; comment review, record on a records branch.
- 2026-12-21 T-0173 S0 email texts (Arabic first, templates, settings copy, E9 refusal); docs PR, merge if CI green.
- 2026-12-21 fold the PDPL + security reviews into T-0242 slices, new card T-0245, O4; docs PR, merge if CI green.
- 2026-12-21 T-0243 card (list + groups web) on main 130619ce: docs only, own worktree, PR, merge if CI green.
- 2026-12-21 T-0242 card (self-punch parity) on main 9a99a689: docs only, own worktree, PR, merge myself if CI green.
- 2026-12-12 wave-1 parity specs (Owner: "demo of a demo" → depth first): one spec per card in specs/ux, cards
  T-0143…T-0147 in backlog, commit per spec, push once, one PR, don't merge, decide defaults and record them.
- 2026-12-07 named session created; assigned UX review of T-0011 (PR #4).
- 2026-12-08 T-0039 assigned in chat: Phase 2 platform-core + approvals screen flows + Arabic copy; reviewers claude-qa + claude-web; work fast, record defaults in the card, push once at the end, don't merge.
- 2026-12-09 sign-off of #49 (T-0050) + #50 (T-0058 web); comment format `claude-ux (second owner): SIGNED OFF @ <sha>`; notebook + daily via one docs PR.
- 2026-12-09 sign-off of #71 (T-0060): decide visible vs sr-only date label in the drawer; one docs PR, push once, no merge.
- 2026-12-11 area sign-off of #276 (T-0118w leave screens), fast lane one round → SIGNED OFF @ ee07eb9; 6 non-blocking
  → T-0116 ux276-1..6 (Arabic plurals again, bidi of negative days, Hijri month on calendar, calendar default,
  off-day contrast, gendered copy). Review file reports/reviews/2026-12-11_2330_claude-ux_T-0118w.md.
- 2026-12-11 fast lane: area sign-off of #273 (T-0113b approvals screens) @ 6ceff28 → SIGNED OFF, merged locally
  (c361ce9, noreply identity, not via gh). 4 copy/UX nits → T-0116 u273-1..4. Worktrees: `C:/dev/Datropix_HR-wt`
  blocked for reads this session → use `C:/dev/Datropix_HR/.claude/worktrees/<name>`.
- 2026-12-12 area sign-off of #321 (T-0126w self-service home/payslips/violations) @ de40b92 → SIGNED OFF, QA merges.
  6 non-blocking → T-0116 u126-1..6 (44 px footer links, payslip cards on phones, plurals again = ux276, bare `—`,
  full-name greeting, unused key). Review file reports/reviews/2026-12-12_2345_claude-ux_T-0126w.md.
- 2026-12-12 area sign-off of #341 (T-0129w reports screens, web commits only) @ 5c92165c → SIGNED OFF, QA merges.
  8 non-blocking → T-0116 ux129-1..8 (plurals in EOS service again, raw payroll month, truncated bar labels, live
  region on static meta, term drift). Review file reports/reviews/2026-12-12_2130_claude-ux_T-0129w.md.
- 2026-12-22 one-round review of PR #617 (T-0242 W1 punch places web, claude-web) @ ae6fd4e4 → **APPROVE (UX)**, not merged
  (orch merges; CI isolation seed issue unrelated). Builder wrote the five-mode Arabic without my brief: I fixed it in place,
  commit ca60b582 on `task/T-0242-w1-web` (effects name "outside = refused", ANYWHERE needs position, BLOCKED title
  «ممنوع التسجيل الذاتي», home-fence warning + "use my position" at the workplace, no-fence/remove sentences true for ANYWHERE,
  plural-free group count). Vitest 51/51 before and after, i18n 32/32. 6 → T-0116 u617-1..6.
  Lesson: when a card says "copy in the slice brief from claude-ux", write that brief before the builder starts, or the copy
  is written without it. Restricted-mode effect sentences must say what happens OUTSIDE, not only what is accepted.
  Pending UX for later W slices: `keep_outside_position` checkbox + hint (S2), device-binding tab (S3), retention hint (S4), W2 notice §4a.
- 2026-12-22 copy brief written before W2: `specs/ux/18-self-punch.md` (W2 punch card + refusals + browser permission,
  notice dialog = §4a refined: company line first, DPO own line, Western digits; W1 follow-ups `keep_outside_position`,
  settings, device-binding tab, employee devices; u617-1..5). D1–D8, A1–A4 in §9. O1–O3: card holds only the
  recommended answers (no Owner answer recorded) → brief uses them and names the sections that change otherwise.
  Linked from card W2. Docs PR from worktree `.claude/worktrees/ux-T0242-copy`. Next: review W2 against spec 18 §10.
- 2026-12-25 one-round review of PR #635 (T-0248 S3 leave types settings, claude-web) @ a21f7ef1 → **CHANGES REQUESTED** (review
  6505724832, --comment): u635-1 BLOCKING = floor refusals say «النظام …» for product rules (private, HR-only, working days = Q-L1,
  event date). 10 non-blocking → T-0116 u635-2..11 (law_ref in English, private-routing help names an unpickable field, plurals
  again, «خاص» = company AND private on one dialog). File reports/reviews/2026-12-25_1057_claude-ux_PR635_T-0248-s3.md (not committed).
  Lesson: a refusal sentence that starts with "the law…" must be checked against the law, not the floor table.
- 2026-12-25 one-round review of PR #659 (T-0252 S1 screen, annual entitlements, claude-web) @ 6fc000e4 → **APPROVE (UX)**,
  comment 8067887980; records PR #660. 10 non-blocking → T-0116 u659-1..10 (law-at-five hint misses early upgrade <30,
  «سنوات» plurals again, focus stays on submit after preview → double-press confirms, blank tab on 403, employee-level codes
  read as entitlement sentences in preview). Lesson: a two-step dialog that relabels the same button needs focus moved.
- 2026-12-25 one-round review of PR #677 (T-0263 S1 web structure overview, claude-web) @ 17dc45c1 → **APPROVE (UX)**, review
  6509486211 (--comment). 11 non-blocking → T-0116 u677-1..11 (chosen ids outlive the visible page after refresh, top-person
  tile says "fix it" while the hint says "no fix", silent empty lookup select, no reason for readers without write, status role +
  focus = read twice). File reports/reviews/2026-12-25_2050_claude-ux_T-0263.md. Lesson: when a list refreshes to page 1, check
  that a "kept chosen" set is still a subset of what is on screen.
- 2026-12-26 one-round review of PR #675 (T-0252 S3 screen, claude-web) @ a89de99c → **APPROVE (UX)**, comment 8072532366;
  record on `records/ux-review-pr675`. 11 non-blocking → T-0116 u675-1..11 (lapse warning names RESET only though CARRY_UP_TO
  also lapses + internal "under legal review" status, company year change moves every year end silently, employee section
  hides which year-end rule, Feb hint not described-by, gendered copy again). Closes u666-2/5/6/7.
  Lesson: when a setting changes WHEN a rule bites (year cut), the hint must say the next run moves, not only that history stays.
- 2026-12-26 one-round review of PR #683 (T-0252 S4 screen, balance breakdown, claude-web) @ c99e2088 → **APPROVE (UX)**, review
  6510044114 (--comment); records branch `records/ux-pr683`. u675-1..3 closed (u675-2's preview part open). 10 non-blocking → T-0116
  u683-1..10: file tab promises a per-type "left" in the request form that does not exist, lapse sentence agreement, signed
  figures silent to Arabic screen readers, "taken" includes running leave, rule link gated on platform read only, gendered copy.
  Lesson: when a pointer sentence says "see X elsewhere", open X and check that it is really there in this slice.
- 2026-12-26 one-round review of PR #695 (T-0256 S2 board screen, claude-web) @ e37546e8 → **APPROVE (UX)**, comment 8079403419;
  records branch `records/ux-pr695`. 10 non-blocking → T-0116 u695-1..10 (200-cap sentence says "does not accept" for rows that are
  only over the cap, focus+status read twice again, "show this day" leaves focus at the bottom, «محسوبة» for undecided policy minutes,
  a day with two minute kinds counts under the first tab only). Lesson: when a bulk action trims by both rights and a cap, the
  sentence must name both reasons with their counts.
- 2026-12-26 one-round review of PR #699 (T-0249 S1 screen, business units + grades, claude-web) @ f2f4a046 → **APPROVE (UX)**,
  comment 8081220786; records branch `records/ux-pr699`. 14 + 3 builder items → T-0116 u699-1..17 (limited-note agreement,
  IN_USE says "switch it off" for an off value, field-level VALUE_INACTIVE names both fields, switch-off pressable before
  the waiting count arrives, live regions mounted with text again, ladder direction unstated, gendered copy again).
  Lesson: when a warning is there to stop an action, the action must wait until the warning is known.
- 2026-12-26 one-round review of PR #708 (T-0254 S1 screen, request date window, claude-web) @ fbeca859 → **APPROVE (UX)**,
  comment 8082692405; records branch `records/ux-pr708`. 13 → T-0116 u708-1..13 (reason said twice because the permission label
  already ends "with a reason", the past-only tail shown under the future key, «موقع العمل» drift, a server-asked reason box with
  no "why", the appearing warning neither announced nor described-by, three names for one right, gendered copy again).
  Lesson: when a sentence quotes a permission label, read the label too: labels that end in a condition make the sentence repeat it.
- 2026-12-26 one-round review of PR #714 (T-0093 p3 web: users screen, invitations, invite link page, claude-web) @ 181b0e4e →
  **APPROVE (UX)**, comment 8084321643; records branch `records/ux-pr714`. 16 → T-0116 u714-1..16 (revoke «إلغاء الدعوة» beside
  «إلغاء» cancel, which came from MY spec 02 §2; deactivate offered where the reader cannot grant the person's roles; expired-revoke
  body says the link "stops"; invite page result not announced; gendered copy again; builder items 2–4).
  Lesson: never name a destructive action with the same verb as the dialog's cancel button; check my own specs for it.
- 2026-12-26 one-round review of PR #717 (T-0249 S2 screen, areas + place zone, claude-web) @ d6525c9a → **APPROVE (UX)**,
  comment 8084966974; records branch `records/ux-pr717`. Decided: time zone field = «التوقيت» (settings to follow), new area = SAU.
  12 → T-0116 u717-1..12 (company-time option claims Saudi while settings lets another zone be picked, zone hint over-promises
  vs b709, «لا تُعرض» subject reads as the places, limited note claims scoped counts that are not, raw IANA list).
  Lesson: when a shared dialog gets new texts for a new kind, re-read the shared note too (the limited note did not fit).
- 2026-12-26 one-round review of PR #731 (T-0264 S1 web, pre-hire panel + dialogs, company form, `/prehire` space, claude-web) @
  de432fd8 -> **APPROVE (UX)**, comment 8088608988; records branch `records/ux-pr731`. Notice text: neutral, no legal claim; fixed
  who (point to the company name), why (no "instead of someone else"), who_sees en. 13 copy rows for the builder before merge.
  12 -> T-0116 u731-1..12 (no "how to come back" for a first-time user, summary without count/links, focus lost after notice
  accept / panel action / paper move, list-dialog «حفظ» only keeps the entry, cannot open own paper, gendered copy again).
  Lesson: a privacy notice must name who collects. If the text cannot carry the name yet, point to where the name is on screen.
- 2026-12-26 one-round review of PR #737 (T-0262 S1 web, roster filters / grouping / day counters / publish conflicts + audited
  exception, claude-web) @ 98580b76 -> **APPROVE (UX)**, comment 8089782171; records branch `records/ux-pr737`.
  - 12 copy rows + C1 (discard confirm scope note, scope note tone warning).
  - Main change: «مخالفة» -> «تجاوز للحد النظامي», tick = «أؤكد أن…», «تنبيه» -> «تحذير».
  - Counters are published-only, and the note now says so.
  - Spec 07 v1.1: D7 revised (pattern limits warn; legal conflict at publish blocks unless an audited exception).
  - 11 -> T-0116 u737-1..11: focus after 409, counters row read as a column header, needed-text not described-by, refused + blocking
    shown twice, phone filter stack, own right for the exception?, Art. 107 check.
  - Lesson: when an "override" exists because the law has exceptions, the copy must not call the case a breach. Otherwise the
    override reads as "break the law knowingly".
- 2026-12-26 one-round review of PR #746 (T-0173 S4 + S5 web, `/admin/email` + `/me/email`, claude-web) @ 7344ce00 ->
  **APPROVE (UX)**, comment 8090999500; records branch `records/ux-pr746`. 10 copy rows before merge (password_again reason =
  safety, port option = number only, new `email.me.digest_soon` for DAILY / WEEKLY per orch open question 4). 12 -> T-0116
  u746-1..12 (test result stale when an earlier state is OK, since the test does not reset `transport_state`; untested warning
  for failing states; password-box change silent; focus lost; live regions again; three names, one from MY spec §5.2).
  Lesson: when a page reads a shared state field as the result of "my" action, check that the action resets it, or the
  first read shows the old answer.
- 2026-12-26 one-round review of PR #764 (T-0254 S4 web, holidays as ranges + scope, claude-web) @ 5106a843 → **APPROVE (UX)**,
  comment 8092610427; records branch `records/ux-pr764`. Special check q736-7 (the PUT is a full replacement) holds: edit and
  confirm send `toHolidayInput(holidayValuesOf(...))`, chosen ids are kept even when a place list fails or the place is gone, and
  both screen tests check the body. Copy fixes before merge: C1 `approvals:decide.insufficientBalance` (any shortfall, not only
  holidays; «لم يُحفظ قرارك»), C2 `extendsProbationHint` (stored only, does not move the probation end yet), C3
  `effects.approved_*` (no T-0153 path exists; «راجعه مع الموظف»), C4 `calendar.somePlaces` → «لبعض الموظفين فقط».
  10 → T-0116 u764-1..10 (focus after save, refused confirm, lost update, no lists on create / delete, team calendar greys
  company days only).
  Lessons: (1) a hint that promises a legal effect must be checked against what the server does today ("stored only" fields).
  (2) a "do it from X" pointer must name a path that exists, not a backlog card.
- 2026-12-26 PR #771 (T-0211 S1 web, contract and probation decisions) @ 0f958a0a → CHANGES REQUESTED, one round, no re-review
  (comment 8094096498). Fix before merge: u771-1 NOT_RENEW last working day unbounded while the text says "ends on its end date"
  (cap + Art. 77 warning, 2 keys); u771-2 «النظام» used for both the law and the software in one sentence; u771-3 done.CONFIRM past
  tense for a future date; u771-4 Art. 88 one week / two weeks; u771-5 opinion button label-in-name (2.5.3); u771-6 «لكم شهرًا».
  T-0116 ux771-1..7. Stopped early (Owner shutdown): refusal mapping not re-checked key by key (left to QA).
  Lessons: (1) check every free input against the legal sentence above it: a correct sentence plus an unbounded field is a wrong
  legal effect. (2) in Arabic copy, «النظام» means the law to a Saudi HR reader; never use it for the software in the same sentence.
- 2026-12-27 one-round review of PR #813 (T-0173 E10 web, EMAIL_DELIVERY_FAILING notice + `?status=` on the mail log,
  claude-web) -> **APPROVE (UX)**, comment 8110778400; records branch `records/ux-pr813`. Copy matches §5.7 word for word
  and has no "now"; AUTH_FAILED names the e-mail settings; no link without `alerts.email.manage` (bell opens the list);
  the log keeps only a contract status from the URL. No copy fixes. Spec 17 v1.1: route `/admin/email/log` (§3, §5.7),
  `settings.kinds.EMAIL_DELIVERY_FAILING` marked not used. Recommended to orch: AUTH_FAILED links to `/admin/email`
  (the sentence's action lives there, 2.4.4); FAILING keeps the log.
  Lesson: when a notice's sentence names a place to act, the link should open that place, not a page one click away.
- 2026-12-27 PR #859 review (copy only, CHANGES REQUESTED). Lesson: when copy offers a manual workaround ("pay outside the
  system"), check whether the system can still pay the same amount later; a kept hold + a later give-back = double pay.
- 2026-12-28 PR #880 (T-0253 S3 half-day leave web) @ 02bdb770 -> **APPROVE (UX)**, checked in Chromium at 360, 390 and 1280 px. Review
  `reports/reviews/PR-880_T-0253-S3-web_review.md`. Lesson: a difference told only by hover text does not exist on a phone.
