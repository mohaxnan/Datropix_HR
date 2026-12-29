import { describe, expect, it } from 'vitest';
import { buildPlainTokensCss, buildTokensCss, colorTokenNames, contrastRatio, palette, payrollScope, themes, type ColorTokenName } from '../src/index.ts';

const AA_NORMAL_TEXT = 4.5;

/** Foreground/background pairs that carry text. Every one must meet WCAG AA in every theme. */
const textPairs: Array<[ColorTokenName, ColorTokenName]> = [
  ['foreground', 'background'],
  ['card-foreground', 'card'],
  ['popover-foreground', 'popover'],
  ['primary-foreground', 'primary'],
  ['secondary-foreground', 'secondary'],
  ['muted-foreground', 'muted'],
  ['muted-foreground', 'background'],
  ['muted-foreground', 'card'],
  ['accent-foreground', 'accent'],
  ['destructive-foreground', 'destructive'],
  ['sidebar-foreground', 'sidebar'],
  ['sidebar-accent-foreground', 'sidebar-accent'],
  ['nav-foreground', 'sidebar'],
  ['nav-foreground', 'nav-accent'],
  ['nav-muted-foreground', 'sidebar'],
  ['nav-active-foreground', 'nav-active'],
  ['success-fg', 'success-bg'],
  ['warning-fg', 'warning-bg'],
  ['danger-fg', 'danger-bg'],
  ['info-fg', 'info-bg'],
];

const AA_NON_TEXT = 3;

/**
 * Non-text pairs (WCAG 1.4.11): form-field boundaries and the focus indicator must be ≥ 3:1
 * against every surface they sit on. Decorative dividers (`border`) are exempt.
 */
const nonTextPairs: Array<[ColorTokenName, ColorTokenName]> = [
  ['input', 'card'],
  ['input', 'background'],
  ['input', 'popover'],
  ['ring', 'background'],
  ['ring', 'card'],
  ['ring', 'popover'],
  ['ring', 'sidebar'],
  ['ring', 'accent'],
  ['ring', 'sidebar-accent'],
  ['nav-active', 'sidebar'],
];

describe('themes', () => {
  it.each(['light', 'dark'] as const)('%s theme non-text pairs (inputs, focus ring) meet 3:1', (theme) => {
    for (const [fg, bg] of nonTextPairs) {
      const ratio = contrastRatio(themes[theme][fg], themes[theme][bg]);
      expect(ratio, `${theme}: ${fg} on ${bg} = ${ratio.toFixed(2)}`).toBeGreaterThanOrEqual(AA_NON_TEXT);
    }
  });

  it('uses the Owner-approved primary color #0F5E66 in the light theme', () => {
    expect(themes.light.primary).toBe('#0F5E66');
    expect(palette.teal[700]).toBe('#0F5E66');
  });

  it.each(['light', 'dark'] as const)('%s theme defines every semantic token as #RRGGBB', (theme) => {
    for (const name of colorTokenNames) {
      expect(themes[theme][name], `${theme}.${name}`).toMatch(/^#[0-9A-F]{6}$/);
    }
  });

  it.each(['light', 'dark'] as const)('%s theme work-pattern swatches meet the 3:1 non-text contrast on cards', (theme) => {
    const swatches = colorTokenNames.filter((name) => name.startsWith('shift-'));
    expect(swatches).toHaveLength(8);
    expect(new Set(swatches.map((name) => themes[theme][name])).size).toBe(8);
    for (const name of swatches) {
      const ratio = contrastRatio(themes[theme][name], themes[theme].card);
      expect(ratio, `${theme}: ${name} on card = ${ratio.toFixed(2)}`).toBeGreaterThanOrEqual(3);
    }
  });

  it.each(['light', 'dark'] as const)('%s theme text pairs meet WCAG AA (4.5:1)', (theme) => {
    for (const [fg, bg] of textPairs) {
      const ratio = contrastRatio(themes[theme][fg], themes[theme][bg]);
      expect(ratio, `${theme}: ${fg} on ${bg} = ${ratio.toFixed(2)}`).toBeGreaterThanOrEqual(AA_NORMAL_TEXT);
    }
  });
});

describe('contrastRatio', () => {
  it('matches known reference values', () => {
    expect(contrastRatio('#000000', '#FFFFFF')).toBeCloseTo(21, 5);
    expect(contrastRatio('#FFFFFF', '#FFFFFF')).toBeCloseTo(1, 5);
  });

  it('rejects non-hex input', () => {
    expect(() => contrastRatio('red', '#FFFFFF')).toThrow();
  });
});

describe('buildTokensCss', () => {
  const css = buildTokensCss();

  it('emits light variables on :root and dark variables on .dark', () => {
    expect(css).toContain(':root {');
    expect(css).toContain('  --primary: #0F5E66;');
    expect(css).toContain('.dark {');
    expect(css).toContain(`  --primary: ${themes.dark.primary};`);
  });

  it('resets Tailwind default colors and radius so only tokens exist', () => {
    expect(css).toContain('--color-*: initial;');
    expect(css).toContain('--radius-*: initial;');
  });

  it('maps every color token to a Tailwind utility through a CSS variable', () => {
    for (const name of colorTokenNames) {
      expect(css).toContain(`--color-${name}: var(--${name});`);
    }
  });

  it('sets the approved font, radius and spacing defaults', () => {
    expect(css).toContain('--font-sans: "IBM Plex Sans Arabic", system-ui, sans-serif;');
    expect(css).toContain('--radius-card: 8px;');
    expect(css).toContain('--radius-input: 6px;');
    expect(css).toContain('--spacing: 0.25rem;');
  });

  it('defines a compact density override', () => {
    expect(css).toContain('[data-density="compact"] {');
  });

  it('forces 44px controls on touch screens, for every density', () => {
    const media = css.slice(css.indexOf('@media (pointer: coarse)'));
    expect(media).toContain('[data-density="compact"] {');
    expect(media).toContain('--control-height: 2.75rem;');
    expect(media).toContain('--control-height-sm: 2.75rem;');
  });

  it('owns the type scale (Tailwind default text scale reset) with Latin line heights', () => {
    expect(css).toContain('--text-*: initial;');
    expect(css).toContain('--text-base: 1rem;');
    expect(css).toContain('--text-2xl--line-height: 1.33;');
    expect(css).toContain('--line-height-body: 1.5;');
  });

  it('gives Arabic looser line heights under :lang(ar): body 1.7, small 1.6, headings 1.4', () => {
    const arabic = css.slice(css.indexOf(':lang(ar) {'));
    expect(arabic).toContain('--text-base--line-height: 1.7;');
    expect(arabic).toContain('--text-sm--line-height: 1.6;');
    expect(arabic).toContain('--text-xs--line-height: 1.6;');
    expect(arabic).toContain('--text-2xl--line-height: 1.4;');
    expect(arabic).toContain('--line-height-body: 1.7;');
  });

  it('never uses physical left/right properties', () => {
    expect(css).not.toMatch(/\b(left|right)\b/);
  });
});

describe('buildPlainTokensCss (Keycloak login theme, T-0095)', () => {
  const plain = buildPlainTokensCss();

  it('has no Tailwind at-rules, so a plain browser stylesheet can load it', () => {
    expect(plain).not.toMatch(/@theme|@custom-variant|@import/);
  });

  it('defines every light color token with the same value as the app', () => {
    for (const name of colorTokenNames) {
      expect(plain).toContain(`--${name}: ${themes.light[name]};`);
    }
  });

  it('exposes radius, fonts, type scale and weights as variables', () => {
    expect(plain).toContain('--radius-card: 8px;');
    expect(plain).toContain('--radius-input: 6px;');
    expect(plain).toContain('--font-sans: "IBM Plex Sans Arabic", system-ui, sans-serif;');
    expect(plain).toContain('--text-base: 1rem;');
    expect(plain).toContain('--font-weight-heading: 600;');
  });

  it('keeps the Arabic line heights and the 44px touch targets', () => {
    expect(plain.slice(plain.indexOf(':lang(ar) {'))).toContain('--line-height-body: 1.7;');
    expect(plain).toMatch(/@media \(pointer: coarse\)[\s\S]*--control-height: 2\.75rem;/);
  });

  it('never uses physical left/right properties', () => {
    expect(plain).not.toMatch(/\b(left|right)\b/);
  });
});

describe('payrollScope (T-0278: the look of the payroll pages only)', () => {
  const css = buildTokensCss();
  const scope = css.slice(css.indexOf('[data-theme-scope="payroll"] {'));

  it('stands in its own block and leaves the values of the program alone', () => {
    expect(css.slice(css.indexOf(':root {'), css.indexOf('}'))).toContain('--primary: #0F5E66;');
    expect(scope).toContain('--primary: #101014;');
    expect(scope).toContain('--color-border: var(--border);');
    expect(scope).toContain('--radius-card: 12px;');
    expect(scope).toContain('--button-height: 2.125rem;');
    expect(scope).toContain('.dark [data-theme-scope="payroll"] {');
    expect(scope).toContain('[data-density="compact"] [data-theme-scope="payroll"] {');
    expect(buildPlainTokensCss()).not.toContain('data-theme-scope');
  });

  it.each(['light', 'dark'] as const)('meets WCAG AA in %s', (name) => {
    const theme = payrollScope.themes[name];
    const pairs = [
      ['foreground', 'background'],
      ['card-foreground', 'card'],
      ['popover-foreground', 'popover'],
      ['primary-foreground', 'primary'],
      ['secondary-foreground', 'secondary'],
      ['muted-foreground', 'background'],
      ['muted-foreground', 'muted'],
      ['accent-foreground', 'accent'],
      ['destructive-foreground', 'destructive'],
      ['success-fg', 'success-bg'],
      ['warning-fg', 'warning-bg'],
      ['danger-fg', 'danger-bg'],
      ['info-fg', 'info-bg'],
      ['success-fg', 'chip-success'],
      ['warning-fg', 'chip-warning'],
      ['danger-fg', 'chip-danger'],
      ['info-fg', 'chip-info'],
      ['foreground', 'chip-neutral'],
      ['table-head-foreground', 'table-head'],
      ['foreground', 'backdrop'],
      ['muted-foreground', 'backdrop'],
    ] as const;
    for (const [fg, bg] of pairs) expect(contrastRatio(theme[fg], theme[bg]), `${fg} on ${bg}`).toBeGreaterThanOrEqual(4.5);
    for (const bg of ['background', 'card', 'popover'] as const) {
      expect(contrastRatio(theme.ring, theme[bg]), `ring on ${bg}`).toBeGreaterThanOrEqual(3);
      expect(contrastRatio(theme.input, theme[bg]), `input on ${bg}`).toBeGreaterThanOrEqual(3);
    }
  });
});
