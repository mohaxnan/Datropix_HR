# T-0129w — Reports screens (web part of T-0129)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (reports) |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | T-0129 backend contract + generated client (branch `task/T-0129-reports-export`, commit 8cdd8203 — taken as is), T-0117 people, T-0121 payroll runs |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); claude-ux optional |
| File locks | `web/src/modules/reports/**` (new), `web/src/mocks/{reportsHandlers.ts (new),mockApiClient.ts}`, `web/src/app/{App.tsx,layout/NavLinks.tsx}`, `packages/i18n/{locales/*/reports.json (new),locales/*/common.json,src/reports.ts (new),src/index.ts,package.json,test/i18n.test.ts}`, `contracts/openapi.yaml` + `packages/api-client/src/schema.d.ts` (copied unchanged from the T-0129 branch) |
| Created | 2026-12-12 (claude-web, on orch instruction "REPORTS screens") |
| Started | 2026-12-12 (claude-web) |

## Goal
Report screens on the `/v1/reports/*` contract: a catalog of the reports the user may open, grouped, one line each,
and one page per report (headcount, attendance, leave, payroll, expiring documents, EOS liability, loans, discipline)
with filters in the URL, summary tiles, tables, "تصدير Excel", empty / error / denied states and print.

## Acceptance criteria
- [x] `/reports`: `GET /v1/reports` → only the allowed reports, in 4 groups (people, time, money, risk), name + one line,
      link per report; 403 → denied state; empty list → empty state. Menu item "التقارير" (one line in NavLinks).
- [x] One page per report at `/reports/<slug>`; each: back link, title + line, Print, Export Excel, filters, meta line
      (period / as-of with the shared Hijri/Gregorian date helper), tiles, table(s); loading / error (retry) / denied /
      empty; a server 400 (period too long, bad dates) → a plain message to change the filters.
- [x] Filters in the URL (`from`, `to`, `as_of`, `entity`, `unit`, `within`, `run`): applied with a form (pushes
      history — Back works), malformed URL values dropped, `from > to` and `within` outside 1–365 checked before the
      call. Each call sends only the parameters its operation takes.
- [x] Payroll: entity + run picker first (runs from `/v1/payroll/runs`), no report call and Export disabled until a run
      is picked; "not approved yet" banner for runs before APPROVED / LOCKED.
- [x] Export Excel: `GET …/xlsx` with `parseAs: 'blob'` and the same filters, saved as `<slug>-<today>.xlsx`;
      busy text + disabled while running; failure shown under the button with the request reference.
- [x] Charts only where they help: headcount by department, payroll net by department — plain HTML/CSS bars, values
      as text (screen-reader row "name: value"), no chart dependency.
- [x] Money from integer halalas (integer arithmetic), leave days from `*_x100`, Saudization from basis points.
- [x] Phone: every table in its own focusable `overflow-x-auto` region (cells `whitespace-nowrap`), never the page.
      Print: filters / buttons / back link `print:hidden`, tables `print:overflow-visible`.
- [x] Arabic RTL first; ar + en strings in a lazy `reports` namespace; Arabic plural forms (zero/one/two/few/many/other)
      for employees and days; i18n test now checks every plural form per language (same hunk as PR #329).
- [x] Lazy everywhere: one lazy route in the shell, then one chunk per report page + the catalog.
- [x] MSW mock (`vite --mode mock` + tests) with the backend paths, 403 / 400 behaviour and xlsx bytes.

## Decisions (defaults taken, Owner asked for speed — reviewer may challenge)
- R1 Contract: taken from the backend branch, then the branch was merged with main and with backend PR #332
  (f15238ef) → contract identical to #332. This PR is therefore stacked on #332: merge #332 first, then the diff of
  this PR is web + i18n + ai-workspace only. Generated types only (`Schemas[...]`), no draft casts.
- R2 Groups: people = headcount; time = attendance, leave; money = payroll, EOS liability, loans; risk = expiring
  documents, discipline.
- R3 URL names are short (`entity`, `unit`, `within`, `run`) and mapped to the API names in one table (reportsModel).
- R4 Empty date filters are not sent: the server default applies (shown back in the meta line from the response).
- R5 Filter options: legal entities (`/v1/tenancy/legal-entities`) and departments (`/v1/people/org-units`, flat,
  sorted by name); a failed lookup leaves only "all".
- R6 Export file name `<slug>-<today>.xlsx` (the response's Content-Disposition is not read through the client).
- R7 Shell edits kept minimal because of PR #329: App.tsx (1 lazy + 2 route lines), NavLinks (1 icon import + 1 line),
  common.json (1 key each), i18n index (1 word), package.json (1 export), mockApiClient (2 lines). The i18n plural test
  hunk is byte-identical to #329's so that part merges cleanly.

## Evidence
- `npx tsc -p web/tsconfig.json` → no errors.
- `npx vitest run --root web src/modules/reports` → **26 passed (26)** (model, catalog allowed/403/empty/menu, 7 pages
  in English with table + export + scroll region, headcount chart + URL filters, apply → URL + reload, client period
  check, server 400, empty, denied, Arabic plurals, EOS money + warning, export blob + name + query, export busy +
  failure, payroll pick run → URL → report).
- `npm test -w @datropix/i18n` → **26 passed (26)** (reports key parity, plural forms ar/en, Arabic script).
- `npm run lint -w @datropix/web` → exit 0 (ESLint logical-CSS + token rules, Stylelint).
- `npm run build -w @datropix/web` → `check-bundle-budget: 123 chunk(s), largest index-*.js 495.2 kB ≤ 500 kB`
  (limit not raised).
- Full web suite (before the main merge): 689/697 passed; the 8 failures were timeouts in unrelated modules under
  machine load (5 s default) — rerun with `--testTimeout=30000`: all pass except `routing.test.tsx` (lazy first-import
  timing, 1 s find), which passes on a plain rerun (5/5).
- Re-sync: merged `origin/main` 79fb83cd (incl. #331) and backend PR #332 head f15238ef (claude-orch request). Contract
  + client byte-identical to #332 (`git diff --shortstat pr/332 HEAD -- contracts packages/api-client` → empty). After
  the merges: tsc clean, `src/modules/reports` + `src/app` 53/53, i18n 26/26.
- Area sign-off on #332 (contract scope) posted: APPROVE @ f15238ef.

## Not verified
- Real browser: RTL layout, print preview and phone width were not checked in a real browser this session (jsdom only).
- Against the real backend: the screens were built on the contract + MSW mock; the T-0129 backend is not merged.

## Follow-ups (proposed, not done)
- Department filter as a tree (indented by parent) instead of a flat sorted list.
- Read the file name from `Content-Disposition` once the client exposes the response headers for blobs.
