# DESIGN SYSTEM — direction (default proposal)

> Status: APPROVED v1.0 (Owner 2026-12-07) (T-0022) · Author: claude-orch · Approval: Owner — defaults APPROVED 2026-12-07
> Rule: everything visual comes from tokens (extensibility.md §1). Changing the look = changing tokens, never components.

## 1. Principles
1. **Arabic first, RTL native**: designed in Arabic, then mirrored to English. Logical CSS only (`ms-/me-`, `start/end`), never `left/right`.
2. **Calm and dense**: HR people work all day in it, so quiet colors, clear hierarchy, and many rows visible without clutter.
3. **Every state designed**: loading (skeleton), empty (what to do next), error (what happened + retry), denied, stale data ("as of …").
4. **Action close to information**: the "Today" board pattern, where each item carries its buttons.
5. **Accessible**: WCAG 2.2 AA contrast, full keyboard, visible focus, 44px touch targets on mobile.

## 2. Tokens (packages/design-tokens)
| Group | Default |
|-------|---------|
| Font | **IBM Plex Sans Arabic** (Arabic + Latin, free license, good numerals); fallback system-ui. Mono: IBM Plex Mono |
| Numerals | Western digits (0-9) by default; tenant setting can switch to Arabic-Indic |
| Primary color | Deep teal `#0F5E66` (trust, not the green used by government apps) |
| Neutrals | Slate scale 50–950 |
| Semantic | success green, warning amber, danger red, info blue; each with bg/fg/border tokens |
| Radius | 8px (cards), 6px (inputs), full (badges) |
| Spacing | 4px scale |
| Density | `comfortable` / `compact` (user setting) |
| Themes | light (default) + dark; tenant may set primary color + logo (white-label later) |
| Motion | Motion library; 150–250ms, ease-out; respects `prefers-reduced-motion` |

## 3. Components (shadcn/ui base, wrapped in our own layer)
App shell (side nav on the right in RTL, top bar with search + company switcher) · Data table
(sort, filter, column chooser, saved views, export, sticky header, row actions) · Item card for the
"Today" board · Employee header · Tabs · Forms (validation inline, ar/en labels) · Date picker
(Hijri + Gregorian side by side) · Money input/display (SAR, halalas internally) · Status badge
(with source tag: Jisr / Native) · Timeline · Approval chain viewer · Confirm dialog with preview
(used for every write to an external system) · Toasts · Empty/error states.

## 4. Data display rules
- Dates: shown as "12 جمادى الآخرة 1448 · 03 Dec 2026" (Western digits by default) per user preference; storage per CONSTRAINTS §6 (civil dates = DATE).
- Money: `12,500.00 ر.س` with tabular numerals; negative in danger color with minus sign.
- Masked identifiers: `•••• 4821` + "reveal" (permission + audit).
- Source and freshness on every mirrored record ("من جسر · قبل 4 دقائق").

## 5. Where it lives
`packages/design-tokens` (single source; generates Tailwind config + CSS variables) ·
`web/src/components/ui` (wrapped shadcn) · Storybook-like catalog page in dev builds for review.

## 6. Owner preferences — DECIDED 2026-12-07: all defaults (teal, light theme first with dark ready in tokens, IBM Plex Sans Arabic, Western digits)
1. Primary color: teal (default) or another one / company brand?
2. Light only at start, or light + dark?
3. Font: IBM Plex Sans Arabic OK?
4. Digits: Western 0-9 or Arabic-Indic ٠-٩?
Defaults are safe; any answer changes tokens only.
