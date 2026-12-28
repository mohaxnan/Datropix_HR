/**
 * Design tokens — the ONLY place where colors, fonts, radius, spacing and motion values live.
 * Source: ai-workspace/architecture/design-system.md §2 (defaults approved by the Owner 2026-12-07).
 * Changing the look = changing this file; components only reference semantic tokens.
 */

/** Raw palette. Not exposed as utilities — components use the semantic `themes` below. */
export const palette = {
  white: '#FFFFFF',
  /** Deep teal; brand primary is 700 = #0F5E66. */
  teal: {
    50: '#EFF8F8',
    100: '#D5EEEF',
    200: '#ACDCDF',
    300: '#73C1C5',
    400: '#3E9FA6',
    500: '#23838B',
    600: '#166F77',
    700: '#0F5E66',
    800: '#0F4C53',
    900: '#0F3F45',
    950: '#06262B',
  },
  /** Neutral scale of the light theme: near-black ink, cool greys (T-0278 S1). */
  ink: {
    0: '#FFFFFF',
    25: '#F8F8FB',
    50: '#F5F5F5',
    100: '#F3F3F8',
    200: '#E8E8F0',
    300: '#DDDDE7',
    500: '#91919E',
    600: '#6B6B75',
    700: '#45454D',
    900: '#101014',
  },
  slate: {
    50: '#F8FAFC',
    100: '#F1F5F9',
    200: '#E2E8F0',
    300: '#CBD5E1',
    400: '#94A3B8',
    500: '#64748B',
    600: '#475569',
    700: '#334155',
    800: '#1E293B',
    900: '#0F172A',
    950: '#020617',
  },
  /** Status colours of the light theme: a pale fill for messages, a stronger one for chips. */
  status: {
    success: { pale: '#EFFAF3', chip: '#D9F7E3', line: '#58B07B', text: '#17653A' },
    warning: { pale: '#FFF6DC', chip: '#FBDC9A', line: '#DFA839', text: '#6B4300' },
    danger: { pale: '#FDF2F1', chip: '#FBDCD9', line: '#E2A29D', text: '#8E251D' },
    info: { pale: '#F2F6FE', chip: '#E6EEFC', line: '#A9C0EA', text: '#234A8F' },
  },
  green: { 50: '#F0FDF4', 200: '#BBF7D0', 300: '#86EFAC', 700: '#15803D', 800: '#166534', 950: '#052E16' },
  amber: { 50: '#FFFBEB', 200: '#FDE68A', 300: '#FCD34D', 800: '#92400E', 950: '#451A03' },
  red: { 50: '#FEF2F2', 200: '#FECACA', 300: '#FCA5A5', 700: '#B91C1C', 800: '#991B1B', 950: '#450A0A' },
  blue: { 50: '#EFF6FF', 200: '#BFDBFE', 300: '#93C5FD', 800: '#1E40AF', 950: '#172554' },
  /** Work-pattern swatches: 8 distinct hues, light = deep (on white), dark = soft (on slate-900). */
  shift: {
    light: ['#0F766E', '#1D4ED8', '#6D28D9', '#BE185D', '#C2410C', '#15803D', '#A16207', '#475569'],
    dark: ['#5EEAD4', '#93C5FD', '#C4B5FD', '#F9A8D4', '#FDBA74', '#86EFAC', '#FCD34D', '#CBD5E1'],
  },
} as const;

/** Names of the semantic color tokens every theme must define (shadcn/ui naming + our status colors). */
export const colorTokenNames = [
  'background',
  'foreground',
  'card',
  'card-foreground',
  'popover',
  'popover-foreground',
  'primary',
  'primary-foreground',
  'secondary',
  'secondary-foreground',
  'muted',
  'muted-foreground',
  'accent',
  'accent-foreground',
  'destructive',
  'destructive-foreground',
  'border',
  'input',
  'ring',
  /** The product name; everything else that calls for attention uses `primary`. */
  'brand',
  'sidebar',
  'sidebar-foreground',
  'sidebar-accent',
  'sidebar-accent-foreground',
  'sidebar-border',
  'success-bg',
  'success-fg',
  'success-border',
  'warning-bg',
  'warning-fg',
  'warning-border',
  'danger-bg',
  'danger-fg',
  'danger-border',
  'info-bg',
  'info-fg',
  'info-border',
  // Chips (status badges) carry a stronger fill than a message box of the same status; text and line are shared.
  'chip-success',
  'chip-warning',
  'chip-danger',
  'chip-info',
  'chip-neutral',
  // Table header rows of lists.
  'table-head',
  'table-head-foreground',
  // Work-pattern colours (T-0144w): a square next to the pattern name, never the only cue.
  'shift-1',
  'shift-2',
  'shift-3',
  'shift-4',
  'shift-5',
  'shift-6',
  'shift-7',
  'shift-8',
] as const;

export type ColorTokenName = (typeof colorTokenNames)[number];
export type ThemeColors = Record<ColorTokenName, string>;
export type ThemeName = 'light' | 'dark';

const { teal, ink, slate, status, green, amber, red, blue, white, shift } = palette;

/** `shift-1` … `shift-8` of one theme. */
function shiftTokens(colors: readonly string[]): Record<`shift-${1 | 2 | 3 | 4 | 5 | 6 | 7 | 8}`, string> {
  const [s1, s2, s3, s4, s5, s6, s7, s8] = colors as [string, string, string, string, string, string, string, string];
  return { 'shift-1': s1, 'shift-2': s2, 'shift-3': s3, 'shift-4': s4, 'shift-5': s5, 'shift-6': s6, 'shift-7': s7, 'shift-8': s8 };
}

export const themes: Record<ThemeName, ThemeColors> = {
  light: {
    background: ink[0],
    foreground: ink[900],
    card: ink[0],
    'card-foreground': ink[900],
    popover: ink[0],
    'popover-foreground': ink[900],
    primary: ink[900],
    'primary-foreground': ink[0],
    secondary: ink[100],
    'secondary-foreground': ink[900],
    muted: ink[25],
    'muted-foreground': ink[600],
    accent: ink[100],
    'accent-foreground': ink[900],
    destructive: red[700],
    'destructive-foreground': white,
    border: ink[300],
    input: ink[500],
    ring: ink[900],
    brand: teal[700],
    sidebar: ink[0],
    'sidebar-foreground': ink[900],
    'sidebar-accent': ink[100],
    'sidebar-accent-foreground': ink[900],
    'sidebar-border': ink[200],
    'success-bg': status.success.pale,
    'success-fg': status.success.text,
    'success-border': status.success.line,
    'warning-bg': status.warning.pale,
    'warning-fg': status.warning.text,
    'warning-border': status.warning.line,
    'danger-bg': status.danger.pale,
    'danger-fg': status.danger.text,
    'danger-border': status.danger.line,
    'info-bg': status.info.pale,
    'info-fg': status.info.text,
    'info-border': status.info.line,
    'chip-success': status.success.chip,
    'chip-warning': status.warning.chip,
    'chip-danger': status.danger.chip,
    'chip-info': status.info.chip,
    'chip-neutral': ink[200],
    'table-head': ink[50],
    'table-head-foreground': ink[700],
    ...shiftTokens(shift.light),
  },
  dark: {
    background: slate[950],
    foreground: slate[100],
    card: slate[900],
    'card-foreground': slate[100],
    popover: slate[900],
    'popover-foreground': slate[100],
    primary: slate[100],
    'primary-foreground': slate[950],
    secondary: slate[800],
    'secondary-foreground': slate[100],
    muted: slate[800],
    'muted-foreground': slate[400],
    accent: slate[800],
    'accent-foreground': slate[100],
    destructive: red[700],
    'destructive-foreground': white,
    border: slate[800],
    input: slate[500],
    ring: slate[300],
    brand: teal[300],
    sidebar: slate[900],
    'sidebar-foreground': slate[300],
    'sidebar-accent': slate[800],
    'sidebar-accent-foreground': slate[100],
    'sidebar-border': slate[800],
    'success-bg': green[950],
    'success-fg': green[300],
    'success-border': green[800],
    'warning-bg': amber[950],
    'warning-fg': amber[300],
    'warning-border': amber[800],
    'danger-bg': red[950],
    'danger-fg': red[300],
    'danger-border': red[800],
    'info-bg': blue[950],
    'info-fg': blue[300],
    'info-border': blue[800],
    'chip-success': green[950],
    'chip-warning': amber[950],
    'chip-danger': red[950],
    'chip-info': blue[950],
    'chip-neutral': slate[800],
    'table-head': slate[800],
    'table-head-foreground': slate[300],
    ...shiftTokens(shift.dark),
  },
};

export const fonts = {
  sans: ['"IBM Plex Sans Arabic"', 'system-ui', 'sans-serif'],
  mono: ['"IBM Plex Mono"', 'ui-monospace', 'monospace'],
} as const;

/** Radius: 12px cards, 8px inputs/buttons, full for badges. */
export const radius = {
  card: '12px',
  input: '8px',
  badge: '9999px',
} as const;

/** Spacing base: 4px scale (Tailwind `p-1` = 4px, `p-2` = 8px, ...). */
export const spacingBase = '0.25rem';

/** Layout sizes used by the app shell. */
export const layout = {
  'sidebar-width': '15.5rem',
  /** The closed side navigation: icons only. */
  'sidebar-width-closed': '4rem',
  'topbar-height': '3.5rem',
  'below-topbar-height': 'calc(100dvh - var(--topbar-height))',
  /** Pages use the whole width beside the navigation; the limit only holds back very wide screens. */
  'content-max-width': '120rem',
} as const;

/**
 * Density (user setting): height of fields (`control-height`), buttons, entries of the side navigation and the rows
 * of list tables. A field is a little higher than the button beside it.
 */
export const density = {
  comfortable: {
    'control-height': '2.5rem',
    'control-height-sm': '2rem',
    'button-height': '2.125rem',
    'nav-item-height': '2.25rem',
    'table-head-height': '3rem',
    'row-height': '3.625rem',
  },
  compact: {
    'control-height': '2rem',
    'control-height-sm': '1.75rem',
    'button-height': '2rem',
    'nav-item-height': '2rem',
    'table-head-height': '2.25rem',
    'row-height': '2.625rem',
  },
} as const;

export type DensityName = keyof typeof density;

/**
 * Touch screens (`pointer: coarse`): every control is at least 44px (design-system.md §1.5),
 * whatever the density setting.
 */
export const touchTargets = {
  'control-height': '2.75rem',
  'control-height-sm': '2.75rem',
  'button-height': '2.75rem',
  'nav-item-height': '2.75rem',
} as const;

type TypeStep = 'xs' | 'control' | 'sm' | 'base' | 'lg' | 'xl' | '2xl';

/**
 * Type scale. Arabic (IBM Plex Sans Arabic) has tall ascenders/descenders and diacritics, so it gets
 * looser line heights than Latin: body/table 1.7, small text 1.6, headings 1.4 (applied under :lang(ar)).
 * `control` = the label of a button. Weights: 400 body, 500 labels + navigation, 600 headings. No 700 (heavy for long Arabic text).
 */
export const typography = {
  size: { xs: '0.75rem', control: '0.8125rem', sm: '0.875rem', base: '1rem', lg: '1.125rem', xl: '1.25rem', '2xl': '1.5rem' },
  lineHeight: {
    latin: { xs: '1.5', control: '1.5', sm: '1.5', base: '1.5', lg: '1.5', xl: '1.4', '2xl': '1.33' },
    arabic: { xs: '1.6', control: '1.6', sm: '1.6', base: '1.7', lg: '1.6', xl: '1.4', '2xl': '1.4' },
  },
  bodyLineHeight: { latin: '1.5', arabic: '1.7' },
  weight: { body: 400, label: 500, heading: 600 },
} as const satisfies {
  size: Record<TypeStep, string>;
  lineHeight: Record<'latin' | 'arabic', Record<TypeStep, string>>;
  bodyLineHeight: Record<'latin' | 'arabic', string>;
  weight: Record<'body' | 'label' | 'heading', number>;
};

/** Motion: 150–250ms, ease-out. Consumers must respect prefers-reduced-motion. */
export const motion = {
  durationMs: { fast: 150, base: 200, slow: 250 },
  easeOut: [0, 0, 0.2, 1] as const,
} as const;
