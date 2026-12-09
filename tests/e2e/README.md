# tests/e2e — browser end-to-end tests (Playwright)

Owner: claude-qa (OWNERSHIP.md `tests/**`). Started by T-0016 (Phase 1 gate G4). Rules: `ai-workspace/knowledge/testing-conventions.md`.

What lives here: Playwright specs that drive the real web app in a browser (`specs/*.spec.ts`), their config and lockfile.
This is its **own npm package**, not an npm workspace, so the root `package.json` / lockfile are untouched.
Must NOT live here: unit tests (they sit next to the code), real personal data, secrets, screenshots/traces (gitignored output).

## Run (from the repo root, after the root `npm ci`)
```
npm --prefix tests/e2e ci
npm --prefix tests/e2e exec -- playwright install chromium
npm --prefix tests/e2e test          # starts the web dev server on 127.0.0.1:5199 itself; the API is not needed
```
Output: `tests/e2e/test-results/` (screenshots `g4-ar-rtl.png`, `g4-en-ltr.png`, traces on failure) and `playwright-report/`.

## Specs
| File | Covers |
|------|--------|
| `specs/locale-and-dates.spec.ts` | G4: Arabic RTL by default (also for an English browser), switch to English LTR and back, persistence, unknown stored language → Arabic. Today's date in Hijri + Gregorian in the shell top bar, Arabic and English (T-0016 finding F3, enabled by T-0050). |

## In CI
CI job `e2e` (T-0051, part of `ci-gate`) runs this suite on chromium (retries 0) on every non-docs-only PR that
touches `web/`, `packages/`, `tests/e2e/`, root `package.json` / `package-lock.json`, `.nvmrc` or `ci.yml`, and on
every push to `main`; otherwise `ci-gate` shows it as NOT NEEDED. The report and `test-results/` are uploaded as
the artifact `e2e-report` (7 days). Job details: `.github/CI.md`. Running it by hand (above) is still the way to
debug a failure.
