# web/

React + Vite + TypeScript web app, Arabic RTL first. Owner: claude-web (skeleton: T-0011).
Specs: `ai-workspace/architecture/design-system.md`, `extensibility.md`, `repo-structure.md`.
Change map (invariants, safe changes, guarding tests): [AREA.md](AREA.md).

## Commands (from the repo root)
| Command | What |
|---------|------|
| `npm install` | install all workspaces |
| `npm run dev -w @datropix/web` | dev server (regenerates design-token CSS first) |
| `npm run build -w @datropix/web` | tokens → `tsc` typecheck → `vite build` → `check-built-css` (no physical properties shipped) → `check-bundle-budget` (every JS chunk ≤ 500 kB; entry chunk ≤ 60 kB; start-up JS ≤ 445 kB; page table ≤ 51 kB; no MSW code — T-0134) |
| `npm test -w @datropix/web` | Vitest (app + ESLint RuleTester + Stylelint fixture tests) |
| `npm run lint -w @datropix/web` | ESLint (incl. design-system rules) + Stylelint |
| `npm test --workspaces --if-present` | all workspace tests (web, design-tokens, i18n, date-utils); `--if-present` skips `packages/api-client`, which has no test script |

## Talking to the API (T-0026)
- Screens reach the API only through the generated client (`packages/api-client`) via `useApiClient()`
  (`src/lib/api.tsx`); no hand-written `fetch`. The browser calls the API on the web origin (no CORS, no API
  address in the bundle).
- `vite dev` / `vite preview` forward `/health` and `/v1` to `WEB_API_PROXY_TARGET` (shell env, read only by
  `vite.config.ts`, never sent to the browser; default `http://127.0.0.1:8080` = the API's default bind address).
- Manual check against a local API (database, migrate and API steps are owned by `backend/README.md` and
  `infra/docker/README.md` — if they differ, those files win):
  1. Postgres + migrations, inside `backend/`: `docker compose -f ../infra/docker/docker-compose.yml up -d`, then
     `cargo run -p db --bin migrate` with `DATABASE_MIGRATOR_URL` set (value in the root `.env.example`).
  2. API, inside `backend/`: `cargo run -p api --bin api` — the `api` package has two binaries (`api`,
     `dump-openapi`), so `--bin api` is required. It needs `DATABASE_URL` (app_user, see `.env.example`); cargo does
     not read `.env`, so export it first (bash `export DATABASE_URL=…`, PowerShell `$env:DATABASE_URL = '…'`).
     It listens on `API_BIND_ADDR` (default `127.0.0.1:8080`).
  3. Web, from the repo root: `npm run dev -w @datropix/web` (if the API is not on the default address, set
     `WEB_API_PROXY_TARGET` first), then open the printed URL.
  4. The top bar shows "متصل / Connected". Stop the API →
  within 60 s (or after "re-check") it shows "غير متاح / Unavailable" with a re-check button. When the API runs but its
  database does not (T-0035 contract: 503 `SERVICE_UNAVAILABLE`, `details: [{field: database, code: UNAVAILABLE}]`)
  it shows "البيانات غير متاحة مؤقتاً / Data temporarily unavailable". Each state also has its own icon shape
  (check / triangle / X / spinner), so colour is never the only signal (WCAG 1.4.1). Polling pauses while the tab is hidden and re-checks when it is shown again.

## Attachments (T-0111 F2)
The one way to attach files to a record. Import only `@/components/attachments`; the control and its strings load lazily.

```tsx
import { Attachments } from '@/components/attachments';

<Attachments
  ownerType="…"            // code the owning module registered in the backend (`api::file_owners()`)
  ownerId={entry?.id ?? null} // null until the record is saved: chosen files wait, then go by themselves
  readOnly={monthIsLocked}  // open only
  onSummaryChange={setFiles} // { loaded, pending, notUploaded, attached, checkFailed }
/>
```

- Save the record first, set `ownerId`, and keep the control on the screen until `pending` is 0. Leaving earlier stops
  the upload; the file then shows as "upload not finished" next time.
- Never block the save on files: with the storage off (503) the record is saved without them.
- `attached` counts only once `loaded` is true (the server's list was read). It includes `checkFailed`, the files that never open.
- Files before their record exists (T-0208): `ownerType={UNSENT_OWNER_TYPE}`, `ownerId={files.owner}` of `noUnsentFiles()`, `onFilesChange`
  into the form's state; `unsentProblem` says why the form cannot go yet, `unsentIds` are the ids it sends. The server moves them to the
  record; what nobody sends is gone after 24 hours. `required`, `help`, `error` and `max` make the control a field of the form.
- `removal="none"` for somebody who may only add; `removal={(id) => …}` when the form decides; `only` shows some files of a record.
- It holds no form field and submits nothing, so it may sit inside a `<form>` or a dialog.
- A file whose check could not be done offers "Check again" to whoever may attach (`readOnly` hides it); a harmful file only its removal.
- A file that is being checked cannot be opened. "Open" asks for the 60-second link at the click and downloads the file.
- Mock: `takeFiles` moves files to a record, `db.modules[ownerType]` is the module's answer (403, 404, 409).
- Tests and `--mode mock`: `createFilesHandlers(createFilesDb({ storageOff, closed, hidden, checks }))` and `seedFile` in
  `src/mocks/filesHandlers.ts`. A name with `harmful` is refused by the mock check, one with `unclear` cannot be checked
  (`scannerDown: false`: checked again, it passes).

Inside: `fileRules` (checks before sending, reason codes), `attachmentQueue` (all behaviour, no React), `filesApi`,
`uploadTransport` (XMLHttpRequest for the progress, under the generated client), `AttachmentControl` (the view).

## Layout
| Path | What |
|------|------|
| `src/app/` | `App` (lazy page routes), providers (i18n, Radix direction, Motion, `AppErrorBoundary`), `i18n.ts`, `layout/` (AppShell, SideNav, MobileNav drawer, NavLinks, TopBar) |
| `src/modules/<module>/` | one folder per product module (mirrors backend modules), each page lazy-loaded; today only `home` |
| `src/components/ui/` | shadcn/ui primitives, adapted to tokens + logical CSS (`components.json` for the CLI) |
| `src/components/common/` | shared composed components (LanguageSwitcher, ApiStatus) |
| `src/lib/` | `cn()`, API client provider (`api.tsx`), `/health` check hook (`apiHealth.ts`); later: dates, money, permissions |
| `src/styles/globals.css` | imports Tailwind + generated `@datropix/design-tokens/tokens.css` |
| `lint-rules/` | local ESLint plugin `datropix`, RuleTester tests, Stylelint fixture tests (excluded from Tailwind scanning) |
| `scripts/` | build guards: `check-built-css.js`, `check-bundle-budget.js` |

## Rules (lint-enforced; every rule has a fixture test in `lint-rules/`)
- `datropix/logical-properties-only`: no `ml/mr/pl/pr/left/right/text-left/border-l/rounded-l…` classes and no
  `marginLeft/left/…` style keys → use `ms/me/ps/pe/start/end/text-start/border-s/rounded-s`.
- RTL and movement: `translate-x-*` does not flip in RTL → only as an explicit pair
  (`ltr:translate-x-2 rtl:-translate-x-2`); `translateX()` / `translate()` strings and CSS are rejected.
  Motion's `x` animation prop is also physical: animate on the y axis or opacity, or flip `x` by direction.
- `datropix/no-hardcoded-design-values`: no hex/rgb/hsl/oklch colors, no Tailwind arbitrary values (`bg-[#…]`,
  `rounded-[3px]`, `[color:red]`, also when built in a template literal), no Tailwind default palette
  (`text-red-500`, `bg-white` — the palette is reset, so they would silently render nothing).
- Inline `style={{…}}`: only `var(--token)` values, or custom properties consumed by a utility
  (`style={{ '--progress': value }}` + `w-(--progress)`). Literals, spreads and style variables are rejected.
- Stylelint (`src/**/*.css`): no color literals; no physical properties; no `font` shorthand; `font-family` and every
  `*radius` only via token vars; no 4-value margin/padding/inset (asymmetric = physical); no `left/right` in
  background/mask/object/transform-origin positions; no horizontal translate.
- Tailwind's default palette, radius and text scales are reset: only token utilities exist.
- Every string comes from `packages/i18n` (ar + en). Direction follows the language (`<html dir>` + Radix provider).

## Must NOT go here
Hand-written API types (use `packages/api-client`, generated), hard-coded strings/colors/sizes,
company-specific code (settings/flags instead), personal data in fixtures.
