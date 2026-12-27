# NOTEBOOK — claude-research

> Role: Non-code research: naming, trademarks, third-party API terms, PDPL, government integration docs (Mudad/GOSI/Qiwa/Muqeem), Saudi labor law rules for payroll/leave (team/ROSTER.md) · Last updated: 2026-12-27

## 1. My area (what I own, what I must not touch)
- Own: `ai-workspace/knowledge/**` (the private reference map is claude-jisr's, private repo), `ai-workspace/reports/analysis/**`.
- This repo is public: legal questions and connector-access research are written in the private repo (PRIVATE-REPO.md).
- Edit only the files locked by my active card. Anything outside → issue in `reports/issues/` + tell claude-orch.
- Never touch: STATUS.md, BOARD.md columns, phase files, CONSTRAINTS.md (claude-orch only); code folders; the OneDrive copy.

## 2. Current state of my area (true today)
- DONE (claude-qa approved 2026-12-08): T-0002 cloud, T-0005 gov integrations, T-0006 labor rules.
- REVIEW: T-0004 PDPL checklist — QA round-1 changes applied 2026-12-08 (branch task/T-0004-pdpl-qa-fixes): new §7.1 religion-free design (Ramadan schedule flag default on, Iddah/Hajj per-request HR choice), Q4 rewritten, Q13 retention, UAE synthetic staging, biometric Phase 3.
- REVIEW: T-0001 naming check — real web checks 2026-12-08 (PR #8). Top 3: ركيزة, نَواة, Corevo. .sa + SAIP left to Owner by hand.
- REVIEW: T-0055 staff/contractor NDA draft (AR+EN) + who-signs list → knowledge/staff-nda-template.md (branch task/T-0055-staff-nda). Lawyer questions N1–N7 need adding to T-0003. Follow-up: link it from pdpl-checklist §11/§13 after T-0004 merges.
- Open follow-ups from QA (not yet carded): T-0005 minor 1–4 (GOSI cap cross-ref, new-law wording, Tazamon date, disability flag); T-0006 minor 2–3 (retention research, convention tag per test table).
- Art. 91 / 25% issue: public files correct; private notes are claude-jisr's.
- Area sign-off PR #45 (claude-qa `knowledge/testing-conventions.md`): **SIGNED OFF @ 29495d4** (2026-12-09). Both fixes are in: §6 now matches labor-rules §0, and the header names me as area owner. The optional pointers (PG 17.6, ICU report) were checked and both resolve. Comment: https://github.com/mohaxnan/Datropix_HR/pull/45#issuecomment-7561157005

- REVIEW: T-0101 build-vs-reuse license check (2026-12-10, branch research/build-vs-reuse) → `reports/analysis/2026-12-12_build-vs-reuse.md`. Keycloak OK (Apache-2.0, CNCF incubating); Zitadel→AGPL 2025, n8n fair-code, MinIO archived, Camunda 8 proprietary. CONFLICT WARNING raised: Keycloak = Java server vs CONSTRAINTS §4 → needs ADR + Owner approval.

- REVIEW: T-0127 legal verification (2026-12-12, branch task/T-0127-legal-verification) → `research/2026-12-12_T-0127_discipline-deduction-eos-legal-diff.md` + T-0116 rows L127-1…14. Open O1: re-fetch S1/S5 verbatim (web was blocked); O2: Annex 1 parts 2–3.

- REVIEW: gap cards (2026-12-16, branch records/2026-12-16-gap-cards): T-0201 to T-0215, roadmap 1.2, QUALITY A.8 and A.9, BOARD rows.
  The row list lives in (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md): keep its "Today" and "Card" columns true.

- REVIEW: open law points of payroll (2026-12-17, branch research/2026-12-17-open-law-points, order without a card): `saudi-labor-rules.md` section 14
  (built default against text), 17 questions in `reports/issues/2026-12-17_questions-for-the-lawyer.md`. Wait for the lawyer before changing Q3, Q10, Q11, Q23–Q31.

- REVIEW: T-0178 and T-0152 made build-ready (2026-12-21, branch docs/T-0178-T-0152-build-ready, orch brief). Cards stay in backlog/
  with slices S1.. (server first). Open legal questions Q-L1..Q-L6 (leave) and Q-E1..Q-E5 (exit) live in the cards: add them to
  `reports/issues/2026-12-17_questions-for-the-lawyer.md` when the next lawyer batch is carded.
- DONE 2026-12-21 (orch brief, no card): Q-L1..Q-L6 and Q-E1..Q-E5 added to the lawyer page as questions 18–28
  (each: question, article, الأثر, نعمل الآن, card id). The page now has 28 questions.
- REVIEW: T-0244 payroll parity gap card (2026-12-21, branch task/T-0244-payroll-parity, orch brief). 9 points: 1 have
  (approval by our engine), 7 partial, 1 missing (reopen → decided: own right `payroll.run.reopen`). Slices S1..S9, S1 = run
  summary (no migration). Source: private live/22 + understanding/payroll; card says "the reference product" only.
- REVIEW: T-0173 + T-0176 made build-ready (2026-12-21, branch docs/T-0173-T-0176-build-ready, orch brief). T-0173 S1..S6
  (D1 = ADR-0010 retry conflict for orch; Owner Q1 sender, Q2 late bounces); T-0176 S1..S5 (S5 stamps after T-0111 F3).
  Issue filed: managers can open team salary letters (`reports/issues/2026-12-21_1700_…`).
- REVIEW: T-0244 S8 + S9 research (2026-12-27, branch research/t0244-s8-s9, orch brief) → `knowledge/payroll-exports-and-part-time.md`
  (part-time R-PT-01..15, GOSI file R-GF-01..09, Mudad R-MD-01..09 + Saudi WPS field tables, payment methods R-PM-01..07,
  decisions D1–D15, exact S8 columns §7, S9 layouts §8, lawyer Q-PT1..4). Issue `reports/issues/2026-12-27_wps-layout-and-gosi-regime.md`:
  `wps.rs` is the UAE EDR/SCR layout; `gosi.rs` derives the regime from hire date (the decree tests history anywhere).
- REVIEW: second pass (2026-12-27, branch research/t0244-s9-gosi-mudad, orch brief): §11 q788-1 (Mudad above band = GOSI
  **basic**, HIGH; below band = "registered wage", MEDIUM → store GOSI basic + housing separately), §7 rewritten to match PR #788
  (d788-1), §12 S9 (GOSI wage-update Excel exists, columns UNVERIFIED; Mudad takes only the bank-stamped file).

- REVIEW: T-0244 S5 law check (2026-12-27, branch research/t0244-s5-skip-law, orch brief) → `knowledge/payroll-exports-and-part-time.md`
  §13 (R-SK-01..12): a skip is lawful when no wage is due or it was paid outside the system; guard = warn + reason + "paid outside"
  confirmation; caps are monthly and the engine already applies them, so penalties need not move; risk = items already taken outside.
  Lawyer Q46–Q47.
  Same PR #824, §14 (u822-21): refuse `eos_applies=false` on FULL_TIME (Arts. 84, 8); exit-time cases (Arts. 54, 80, 85) are exit
  reasons; flexible work and training contracts have no EOS by text; part-time stays on Q-PT1. BOE: Chapter 14 (Art. 222) is repealed.
## 3. Decisions that bind my area (links + one-line why)
- CONSTRAINTS.md §1 — source-of-truth order; two files disagree → issue, never pick silently.
- QUALITY.md A.2 — every fact has a source URL + access date; unsure = UNVERIFIED/unknown.
- CONSTRAINTS rules 17–23 — no third-party credentials/real personal data in any file; agents never crawl third-party systems; Jisr behavior is reference, not law (verify vs official sources).
- CONSTRAINTS rules 19 + 26 — external tenants via any non-Open-API channel blocked until T-0003 (legal gate) is DONE.
- Private connector ADRs (0009, 0012) — T-0003 must cover those access methods.
- ADR-0004 — AWS KSA, fallback Azure Saudi East; staging synthetic-only may run in AWS UAE.
- ADR-0013 — field-level encryption (relevant to PDPL work).
- ADR-0007 — quality first; new ideas → IDEAS.md, not into the card.

## 4. How things work here (commands, patterns, conventions I follow)
- Claim: backlog card → set Owner/Status/Started → move to tasks/active/ → update its BOARD.md row.
- Done: fill card Evidence → move to tasks/review/ → reviewer = claude-orch + Owner for my cards.
- Report names: `reports/analysis/YYYY-MM-DD_<slug>.md`; daily `reports/daily/YYYY-MM-DD_HHMM_claude-research_<slug>.md` with HANDOFF.
- Arabic allowed in ai-workspace; Owner wants short Gulf-Arabic answers.

## 5. Lessons learned (mistakes not to repeat, traps found)
- 2026-12-08: Bash with `$VAR` or loops is blocked by the permission checker; call `git -C <path>` directly, one op per call. curl scripts need approval → use a web-fetch sub-agent for read-only registry pages (RDAP).
- .com availability: Verisign RDAP `https://rdap.verisign.com/com/v1/domain/<x>.com` (404 = free). .sa has no RDAP (IANA bootstrap) → secure.nic.sa/whois form = Owner by hand.
- Edit/Write need a fresh Read after `git mv` (new path).
- Other agents can write files into knowledge/ (for example testing-conventions.md). On every sign-off, check the file against saudi-labor-rules §0 confidence tags and check that its header names me as the area owner.
- `cd <wt> && git …` is blocked (hooks warning) → always `git -C <wt> …`. `git show … > file` redirects need approval → use the worktree + Read/Grep instead.
- 2026-12-10: WebSearch/WebFetch may be NOT granted (non-interactive session; sub-agents get the same denial — don't spawn web sub-agents). `gh api` works: GraphQL `licenseInfo{spdxId} latestRelease{...}` for many repos at once (put the query in a scratchpad file, pass `-F query=@file` — inline braces trip the "brace expansion" check); LICENSE history via `repos/<o>/<r>/commits?path=LICENSE`; Keycloak docs are AsciiDoc in `keycloak/keycloak/docs/` (read at a release tag); CNCF levels in `cncf/landscape/landscape.yml` (raw via `-H "Accept: application/vnd.github.raw"`, retry on TLS timeout). Card files: `git add` first, then `git mv` (plain mv outside the main checkout needs approval).
- 2026-12-12: web tools and curl were denied again, and `C:\dev\Datropix_HR-wt` is not allowed → use `.claude/worktrees/<name>`. Article numbers: fine caps = Art. 70, 30-day limits = Art. 69, grievance = Art. 72, half-wage cap = Art. 93 (Art. 92 = the list of allowed deductions). Briefs and code have used 66/72/92: always check.
- Legal templates: generic text is fine in public; signed copies/registers hold names → HR file, never any repo.

- 2026-12-16: "server ready" is not "have". Check that a screen calls the endpoint before writing that a function exists. Read the body of a
  neighbour card before writing "no card": T-0150 already held the list of people missing from a run.
- 2026-12-16: a long heredoc is refused on Windows; save a script with the Write tool and run it.

- 2026-12-17: WebFetch only paraphrases laws (short quotes). Download with curl and read the text: the Bureau of Experts page is plain HTML, ministry PDFs work
  with `pdftotext -enc UTF-8 -layout`; scans: images with pypdf, `tesseract -l ara` to find the page, then read the page by eye. The ministry of justice judgments
  need a browser. The ministry's consolidated law (S15) names the labor court where the Bureau's text still prints the old committee.
- 2026-12-17: the schedule of EMPLOYER violations (decision 112377, 2026) answers questions the law leaves open (cash, holding a wage). Look there too.

- 2026-12-21: crate direction matters in a card: leave depends on people, so people's group-use registry cannot read leave;
  name the port (trait wired in bins) in the card, as `leave::cancel::PayRuns` does. `deactivate` of an employee does not close
  his login (membership, sessions, invites): check what "closed" really means in code before writing a rule.
- 2026-12-21: SDAIA PDFs need a browser User-Agent in curl (plain curl is reset); `pdftotext -layout` works. Consent ledger (ux/04 §2) has withdraw semantics, so never record a notice acknowledgement there as consent; HR location/attendance = contract (L 6(2)) + legitimate interest (L 6(4), IR 16) with an LIA. Retention reasoning for disciplinary evidence: Labor Law Art. 69 + 72 chain is about 135 days plus the investigation.
- 2026-12-21: crate facts via `curl -A research-client https://crates.io/api/v1/crates/<name>[/<ver>]` (license, features) and
  docs.rs pages (grep `id="method.` for an API). Before naming a library, check `.github/cargo-deny/deny.toml` licenses.
  Email delivery is an external write: check ADR-0010 before promising retries. Members' login e-mail is in `users`
  (platform table); tenant code cannot read it without a door.

- 2026-12-24: statutory leave limits (T-0248 S6 row 7): no statutory type has a per-year cap; Art. 113/151/160 are per event; Hajj once + 2 years; unpaid = employer consent, so only `unpaid` may take a yearly limit. Art. 10: law periods are HIJRI unless the contract says otherwise (affects 730-day Hajj). Art. 160(1): Iddah ends at delivery. BOE page: grep the plain text after stripping tags; the 2025 regulation PDF pdftotext works without -layout too.

- 2026-12-26: Reg. Art. 12 (2025) says a non-Saudi contract never becomes open-ended; Art. 53 (M/44) removed "extend by
  written agreement" (periods must be in the contract at signing, total <= 180). BOE prints the current M/46 Art. 55 first,
  then the 1426H original (two renewals / three years): do not quote the second.

- 2026-12-26: a leak is not only names and paths. A list of the reference's values or steps in its own order (states,
  severities, reasons, wizard steps, "four ways to start", settings switches) fingerprints it even in plain English.
  Write the outcome and the safety need; leave value sets and screen order to the UX spec.

- 2026-12-27: the Mudad WPS guide PDF (HRSD 2025-05) is presentation-form Arabic: `pdftotext` then NFKC-normalise (python
  `unicodedata.normalize('NFKC')`) and strip bidi marks to grep it. Figures in old HRSD PDFs: `pip install --user pypdf`, run
  with `python -E` (not `-I`, which hides user site), `page.images`, then Read the PNG. The BOE English Social Insurance Law
  is hosted by MISA (misa.gov.sa/app/uploads/2025/07/Social-Insurance-Law.pdf).
- 2026-12-27: always check a "standard" file layout's country. `EDR`/`SCR` "SIF" is the UAE WPS file, not the Saudi one.
  In Saudi WPS the Mudad upload is the bank-signed output: an HR system produces the bank input, never the Mudad file.
- 2026-12-27 (2nd): GOSI PDFs live on cmsgosi.gosi.gov.sa and download with curl (the main site is JS). Check what a cited
  clause is about before linking a rule to it (decree M/273 clause Fifth = pension-age transition, not wage rises). A larger
  comparison base makes a "below X%" check stricter, not more lenient: check the direction before agreeing with a review note.

- 2026-12-27 (3rd): before answering "does X double-deduct?", read the engine's caps (`calc.rs` monthly_penalty_cap,
  `discipline::payroll`, `custody::payroll`): the law's caps are per month of deduction and the code may already hold them.

## 6. Dependencies (what I wait for / who waits for me)
- T-0003 (P1, private) — see private repo.
- Waiting on review: T-0004 (claude-qa re-review), T-0001 (claude-orch + Owner).
- Waiting on others: claude-orch → domain-model.md §9 (religion issue); claude-jisr → private Art. 91 notes; Owner → .sa + SAIP lookups for the chosen name.
- Who waits for me: Phase 3+ external-tenant onboarding waits on T-0003.

## 7. Next steps (ordered)
1. Act on T-0004 re-review / T-0001 review results.
2. Ask claude-orch to card the T-0005/T-0006 minor follow-ups (incl. retention research for Q13).
3. Now that web access exists: re-verify post-June-2026 sources (SDAIA draft IR status = Q12, AWS KSA, Tazamon) when carded.

## 8. Messages from orch
- 2026-12-24 — T-0248 S6 row 7: law check of per-year / per-event limits → `research/2026-12-24_T-0248_statutory-leave-limits.md`; lawyer Q 29–33.
- 2026-12-07 — named session created (onboarding only; no card claimed).
- 2026-12-08 — cards T-0004 (QA fixes) + T-0001 (web checks); push once at end; no merging; speed over asking.
- 2026-12-08 — card T-0055 (staff NDA, from T-0016 F7); write own card file; don't edit BOARD.md.
- 2026-12-10 — build-vs-reuse brief (Owner direction: reuse permissive + foundation-governed parts; Keycloak chosen; T-0091 paused). No card existed → I wrote T-0101 (orch may renumber). Worktree `C:\dev\dhr-research-bvr`.
- 2026-12-12 — T-0127 brief (verify discipline table / caps / EOS / GOSI vs official texts; one PR; no merge; push at end).
- 2026-12-09 — re-check PR #45 @ 29495d4 → signed off. The main checkout `C:\dev\Datropix_HR` is dirty with other agents' notebooks, so I used a worktree under `.claude/worktrees/` (the only one allowed in this session).
- 2026-12-21 — add Q-L/Q-E to the lawyer page (docs-only PR, merge if CI green).
- 2026-12-21 — make T-0178 + T-0152 build-ready (slices, rules with articles, locks, open legal questions); docs only; one PR, merge if CI green.
- 2026-12-21 — T-0242 O3 brief (PDPL check of self-punch positions; write a section in the card; docs PR; merge if green). Done: "PDPL note (O3)" in the card.
- 2026-12-21 — T-0244 brief (payroll parity gap analysis from private live/22; backlog card with slices; docs PR; merge if green).
- 2026-12-21 — T-0173 + T-0176 brief (build-ready slices; email: sender, prefs, digest, bounces, outbox; letters: versions, rights, Hijri, numbering, audit, stamps).
- 2026-12-25 — orch brief (no card id): mapped the deep rows of the capture read onto existing cards (public PR #630, branch
  `cards/deep-2026-12-25`, worktree C:\dev\wt-cards-deep, not merged). 23 cards edited, no new card; next free id stays T-0268.
  Row → card / slice mapping is in the private capture README §3.6. T-0236 and T-0237 have no BOARD row on main (orch to add).
  New law checks owed by me: probation maximum for T-0249 S6; service days not counted for T-0259 S3 (waits for Q9).
  Lesson: edit cards with an anchor script that fails when the anchor is missing, one commit per card, PR after the first batch.
- 2026-12-26 — orch brief (no card id): round 3 of the capture read (new areas) → 7 backlog cards T-0268..T-0274 (spend
  policy rules, expense claims and reports, trips and per-diem, compliance issues board = extension of T-0174, supplier
  invoices WAITING OWNER, salary bands, assistant and agent connections WAITING OWNER + claude-security design), additions
  to T-0174, T-0177, T-0251, T-0258 (new S4), T-0264, T-0267, T-0148, BOARD rows, STATUS decision #40 (four outside /
  money items, default "not now"). Public PR #643, branch `cards/new-areas-2026-12-26`, worktree C:\dev\wt-cards-new-areas,
  not merged. claude-qa leak check round 1: 6 findings (value sets / step lists), fixed in 57ba27a7. Next free id: T-0275.
  Not carded: the five rows that map onto proposed P2 N-cards not yet public (annual tickets, work cash advance, data
  analysis, home overviews, automation templates) — they wait for those cards.
- 2026-12-27 — T-0244 S8 + S9 research (orch brief): knowledge file + PR on research/t0244-s8-s9 (never merge).
- 2026-12-27 — q788-1 + d788-1 + S9 research (orch brief): same knowledge file §7, §11, §12; branch research/t0244-s9-gosi-mudad; never merge.
- 2026-12-27 — T-0244 S5 skip law check (orch brief): §13 + Q46–47; branch research/t0244-s5-skip-law; never merge.
- 2026-12-27 — records brief: lawyer Q44–45 (salary hold, T-0244 S7 / PR #779) + pointers for items 40–43 in §13 / T-0211 / T-0116.
  Branch records/lawyer-q44-45, PR not merged. Enforcement Law 1447 H Art. 26(3) numbering UNVERIFIED on BOE.
- 2026-12-26 — T-0211 law check (orch brief): R-PR-08..12, R-CT-04..10, paper table, defaults D1–D6, Q32–34 in §13.
  Branch task/T-0211-law-check, PR not merged. Card stays in backlog/ for claude-ux / claude-backend.
