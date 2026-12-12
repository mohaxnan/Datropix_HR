# T-0123w — HR letters screens + public verify page (web part of T-0123)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR |
| Role | claude-web |
| Owner | claude-web |
| Status | REVIEW (whole feature, one PR, stacked on the T-0123 backend branch / PR #306 — merge #306 first) |
| Priority | P1 |
| Depends on | T-0123 backend (PR #306: contract `/v1/letters/*` + generated client); issue `reports/issues/2026-12-12_T-0123-letters-followups-devops-web.md` item 3 |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); claude-ux optional (Arabic copy); claude-security optional (public page shows nothing beyond the API answer) |
| File locks | `web/src/modules/letters/**` (new), `web/src/mocks/{lettersHandlers,mockApiClient}.ts`, `web/src/app/App.tsx`, `web/src/app/layout/NavLinks.tsx`, `web/src/lib/permissions.tsx`, `web/AREA.md`, `packages/i18n/{locales/*/letters.json,locales/*/common.json,src/letters.ts,src/index.ts,package.json,test/i18n.test.ts}`, backlog `T-0116` (lines w123-*) |
| Created | 2026-12-12 (claude-web, on orch instruction "LETTERS screens (card T-0123 web part)") |
| Started | 2026-12-12 (claude-web) |

## Goal
Screens for T-0123 on the real contract: the employee requests a letter (type, language, addressee for embassy /
bank, purpose — required for NOC), sees his letters with their status and downloads the PDF; HR sees every letter,
filters by status, files a letter for an employee, downloads and revokes; HR edits each template per type and
language with the placeholder list; a PUBLIC page `/verify/<code>` (no sign-in) shows valid / not valid + type +
issue date only. Arabic RTL first.

## Acceptance criteria
- [x] Contract-first: every call through the generated client with the T-0123 paths typed; types are
      `Schemas['…']` aliases (`lettersTypes.ts`); PDF via `parseAs: 'blob'`.
- [x] `/letters/mine`: list (own employee id), status badge (icon + text), "issued on", link to the approval request
      while PENDING, "Download PDF" for ISSUED (`<reference>.pdf`), request dialog; not-linked account explained.
- [x] Request dialog: type, letter language (independent of UI language, defaults to it), addressee field only for
      EMBASSY (country) / SALARY_TRANSFER (bank) and required, purpose required for NOC (optional otherwise),
      limits 200 / 500; server field errors mapped (REQUIRED, TOO_LONG, INACTIVE, NOT_LINKED, NO_CONTRACT,
      TEMPLATE_INACTIVE).
- [x] `/letters/manage` (HR): status filter, employee name + code, download, revoke (destructive confirm; row then
      shows REVOKED, no download), "Letter for an employee" (on behalf).
- [x] `/admin/letter-templates`: 5 types × AR/EN table (title, on/off, last change); edit dialog: title, body
      (`dir` follows the template language), on/off, placeholder list (Arabic / English descriptions, server text as
      fallback) that inserts `{{key}}` at the caret; unknown placeholders flagged live and refused before saving
      (same token rule as the server), server UNKNOWN_PLACEHOLDER / OUT_OF_RANGE mapped.
- [x] PUBLIC `/verify` + `/verify/<code>`: rendered OUTSIDE `SessionProvider` / app shell (no `GET /v1/auth/session`,
      no navigation), sign-in page frame with language switch; answers VALID (type + date), REVOKED (type + date,
      "withdrawn"), NOT VALID (nothing else); 429 → "try again in a minute"; network error state; code form
      (tidied to `XXXX-XXXX-…`).
- [x] Every state designed: loading / empty / error / denied (403) / permission-hidden actions.
- [x] ar + en strings (`letters` lazy namespace), nav entries (my letters, employee letters, letter templates).
- [x] MSW handlers (`mocks/lettersHandlers.ts`, synthetic data only) also wired into the demo client.

## Decisions (defaults taken, Owner asked for speed — reviewer may challenge)
- W1 Branch = origin/main + merge of `task/T-0123-letters` (PR #306) for the contract/client; the PR diff shows the
  backend files until #306 is merged.
- W2 Public page lives in the letters module and reuses `AuthLayout` (no new layout); `App` checks `isPublicPath`
  before `SessionProvider`, so the QR link never triggers a session request or sign-in redirect.
- W3 The public page shows exactly the API answer; a revoked letter is labelled "revoked" (type + date shown, as
  backend D8 decided); unknown / malformed / pending look the same ("no valid letter with this code").
- W4 Row buttons carry an `aria-label` = visible text + letter reference (label-in-name), because an sr-only span
  is concatenated without a space by accname.
- W5 Letter list: no detail page (the table shows everything the contract has); a letter request opens nothing new —
  a confirmation notice + the new PENDING row.
- W6 Placeholder descriptions translated per key in the `letters` namespace (server sends English only).

## Evidence
- `web`: `tsc -p tsconfig.json` clean; `eslint . --max-warnings=0` clean; `npm run build` OK (built-CSS check: no
  physical left/right; bundle budget: largest chunk 491.0 kB ≤ 500 kB).
- `web` tests: letters 28/28 (model 11 + screens 17: request / validation / server refusal / empty / not linked /
  permission-hidden / HR filter + revoke + on-behalf / 403 / templates edit + placeholder insert + unknown refused /
  verify valid / revoked / unknown / 429 / typed code / App renders `/verify` without a session call).
  Full suite 656/657 — the one failure (`auth.test.tsx` "signed-in visitor on /auth/login…") is a load-timing flake:
  24/24 when the file runs alone; untouched by this card.
- `packages/i18n`: vitest 24/24 (identical ar/en keys, Arabic in ar, `letters` listed as lazy); `tsc` clean.
- Not done: real-browser RTL check and run against the real API (needs the backend PR merged + demo-up) → backlog.

## Follow-ups (hardening backlog)
- w123-1 real-browser RTL / QR → `/verify` check against the real API (claude-qa demo-up).
- w123-2 letter detail page / approval timeline inside the letter (claude-web, if wanted).
- w123-3 template preview with sample data (needs a preview endpoint — claude-backend).
