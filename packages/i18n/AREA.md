# AREA — `packages/i18n` (UI strings, locales, direction, digits)

Owner: **claude-web** · Second reviewer: **claude-ux** (ai-workspace/team/OWNERSHIP.md, `packages/**`). Change map per
ADR-0014 §2. Purpose and usage: [README.md](README.md).

## 1. Purpose
Every user-visible string of the product, in Arabic (default) and English, plus the small helpers that decide text
direction and the digits used by `Intl` formatters. No logic beyond that.

## 2. Entry points / public interface
| Export (`src/index.ts`) | What |
|-------------------------|------|
| `resources` | the SHELL strings only: `{ ar: { common, auth }, en: { common, auth } }` from `locales/<locale>/<namespace>.json` (in the web start-up JS) |
| `SUPPORTED_LOCALES`, `Locale`, `DEFAULT_LOCALE` (`'ar'`), `isSupportedLocale()` | the locale set; Arabic regardless of browser language |
| `NAMESPACES`, `DEFAULT_NAMESPACE` (`'common'`) | shell namespaces: `common` (shell), `auth` (sign-in pages + account menu, T-0095) |
| `LAZY_NAMESPACES` + one subpath export per module (`@datropix/i18n/<module>` → `src/<module>.ts` → `<module>Resources`) | module namespaces (`attachments` (T-0111 F2: the shared attachment control), `people`, `admin`, `payroll`, `tasks` (T-0148 W1: tasks screens; seeded automatic titles `auto.<key>` take `{{employee}}`), `payrun` (T-0278: the later words of the payroll run page and its timeline, because `payroll` is at its size limit), `roles` (T-0145w: permission labels `perm.<code_with_underscores>` — a web test fails for a server code without one), …): imported only by the module's lazy chunk, never by the shell (T-0121w, T-0134) |
| `directionOf(locale)` | `'rtl'` for ar, `'ltr'` for en |
| `Numerals`, `DEFAULT_NUMERALS` (`'latn'`), `intlLocaleTag(locale, numerals)` | `ar-SA-u-nu-latn` / `en-GB-u-nu-latn` — always pins the digits |
| `locales/{ar,en}/common.json`, `locales/{ar,en}/admin.json` (T-0096), `locales/{ar,en}/auth.json` (T-0095, `invite.*` the invite link page T-0093 part 3; keys never contain dots — test) | the strings (key groups: `app`, `nav`, `language`, `apiStatus`, `home`, `state`, `error`, …) |

## 3. Invariants (must never break)
| # | Invariant | Guarded by |
|---|-----------|-----------|
| L1 | ar and en have exactly the same keys in every namespace | `test/i18n.test.ts` → `namespace "%s" has identical keys in ar and en` |
| L2 | No empty or non-string value | `test/i18n.test.ts` → `%s strings are non-empty strings` |
| L3 | Arabic strings are really Arabic (not an English copy left behind) | `test/i18n.test.ts` → `Arabic strings actually contain Arabic script (except product/language names)` |
| L4 | Arabic is the default locale; direction follows the locale | `test/i18n.test.ts` → `defaults to Arabic`, `maps direction` |
| L5 | Western digits by default; Arabic-Indic only when chosen | `test/i18n.test.ts` → `pins Western digits by default and formats numbers with them in Arabic`, `can switch to Arabic-Indic digits` |
| L6 | No company name, personal data or Jisr wording in strings (CONSTRAINTS rules 20, 30–31) | **manual check** (claude-ux review) |
| L7 | Copy is written for HR users, not developers (no codes, no English server text) | **manual check** (claude-ux review) |

## 4. How to change things safely
- **Add or change a string:** edit the same key in both `locales/ar/common.json` and `locales/en/common.json` in one
  commit; run `npm test -w @datropix/i18n` and `npm test -w @datropix/web` (components assert exact Arabic text).
  Arabic copy goes to claude-ux for review.
- **Rename or remove a key:** search `web/src` for `t('<key>` and template keys (e.g. `` t(`apiStatus.${state}`) ``,
  `error.codes.*`) first; web typecheck does not catch a missing key — the web tests do.
- **Add a namespace (new module)** — lazy, never in `resources` (T-0134; `resources` = shell start-up JS):
  1. `locales/{ar,en}/<module>.json` (same keys);
  2. `src/<module>.ts`: `export const <module>Resources = { ar, en } as const satisfies Record<Locale, unknown>;`
     (copy `src/me.ts`);
  3. `package.json` `exports`: one line `"./<module>": "./src/<module>.ts"`;
  4. `src/index.ts`: append `'<module>'` to `LAZY_NAMESPACES` (one line);
  5. `test/i18n.test.ts`: add the module to the namespace list (L1–L3 then cover it);
  6. web: `src/modules/<module>/use<Module>Translation.ts` (copy `modules/me/useMeTranslation.ts`): registers both
     locales with `addResourceBundle` on the first render of the module's lazy chunk, then `useTranslation('<module>')`.
     Synchronous → the first paint after the `LoadingState` is already translated (no raw keys); the shell never
     imports the hook. Guard: `web/src/app/lazyNamespace.test.tsx`.
  Only strings the shell itself shows (nav labels, top bar, states) go to `common`.
- **Payroll words:** add them to `payroll.json` as to any file. The web loads that file in parts
  (`web/src/modules/payroll/words/table.ts`, T-0280): a new group is in `base`, which every payroll screen has. A big
  group of one area goes into the table, under `work`, `run` or `settings`; then `words.test.ts` says which pages need
  `import '@/modules/payroll/words/<part>'`. `payrollResources` (the whole file) is for tests and mock data only.
- **Add a locale:** a product decision (ADR) — touches `SUPPORTED_LOCALES`, `directionOf`, `intlLocaleTag`, every
  JSON file and the web language switcher.

## 5. Guarding tests
| Test | Run |
|------|-----|
| `test/i18n.test.ts` (all of L1–L5) | `npm test -w @datropix/i18n` |
| `web/src/components/states/states.test.tsx` → `%s has a message in ar and en` (every `ErrorCode` has text) | `npm test -w @datropix/web` |
| `web/src/app/App.test.tsx` (exact Arabic + English shell strings) | `npm test -w @datropix/web` |

## 6. Dependents
- `web/` (i18next resources, `<html lang dir>`, LanguageSwitcher, every component's text).
- `packages/date-utils` (`intlLocaleTag`, `Locale`, `Numerals`).
- Later: email/notification templates may read the same keys (separate card).
