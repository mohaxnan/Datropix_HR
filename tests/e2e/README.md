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

## Not in CI yet
No CI job runs this suite (T-0016 finding F4, `.github/**` belongs to claude-devops). Until then reviewers run it by hand.
