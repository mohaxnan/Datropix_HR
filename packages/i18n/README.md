# packages/i18n/

UI strings and locale helpers shared by web and mobile. Arabic is the default (RTL); English (LTR) is
complete. Owner: claude-web. Change map (invariants, safe changes, guarding tests): [AREA.md](AREA.md).

| Path | What |
|------|------|
| `locales/<locale>/<namespace>.json` | strings; one namespace per product module, `common` for the shell |
| `src/index.ts` | shell `resources` (`common`, `auth`), `LAZY_NAMESPACES`, `SUPPORTED_LOCALES`, `DEFAULT_LOCALE` (`ar`), `directionOf()`, `intlLocaleTag()` |
| `src/<module>.ts` | one lazy module namespace each (`@datropix/i18n/<module>`), loaded with the module's screens |
| `test/i18n.test.ts` | key parity ar ↔ en, no empty strings, Arabic text really Arabic, digits |

Rules:
- Every key exists in BOTH `ar` and `en` (test-enforced). A new module namespace is LAZY (never in `resources`):
  steps in [AREA.md](AREA.md) §4 "Add a namespace".
- Arabic is written first, in clear Gulf-friendly Modern Standard Arabic; never copy Jisr wording (CONSTRAINTS rule 20).
- Numbers/dates use `intlLocaleTag()` so Western digits are the default (tenant may switch to Arabic-Indic).
- New language = add `locales/xx/*.json` + register it here (extensibility.md).
- Must NOT go here: hard-coded strings in components, personal data, Hijri conversion (→ `packages/date-utils`).
