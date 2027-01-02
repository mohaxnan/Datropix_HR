import arCommon from '../locales/ar/common.json' with { type: 'json' };
import enCommon from '../locales/en/common.json' with { type: 'json' };
import arAuth from '../locales/ar/auth.json' with { type: 'json' };
import enAuth from '../locales/en/auth.json' with { type: 'json' };

export const SUPPORTED_LOCALES = ['ar', 'en'] as const;
export type Locale = (typeof SUPPORTED_LOCALES)[number];
export type Direction = 'rtl' | 'ltr';

/** Arabic first: the default regardless of the browser language. */
export const DEFAULT_LOCALE: Locale = 'ar';

/** Namespaces bundled with the app shell (`common` + sign-in). */
export const NAMESPACES = ['common', 'auth'] as const;
export type Namespace = (typeof NAMESPACES)[number];
export const DEFAULT_NAMESPACE: Namespace = 'common';

export const resources = {
  ar: { common: arCommon, auth: arAuth },
  en: { common: enCommon, auth: enAuth },
} as const satisfies Record<Locale, Record<Namespace, unknown>>;

/**
 * Namespaces NOT bundled in `resources`: imported from their own entry (`@datropix/i18n/people`) by
 * the module's lazy screens, so their strings load with those screens, not with the app shell.
 * `admin` moved here in T-0121w (the shell bundle hit its 500 kB budget).
 */
export const LAZY_NAMESPACES = ['people', 'approvals', 'leave', 'time', 'today', 'admin', 'payroll', 'eos', 'loans', 'custody', 'discipline', 'letters', 'me', 'reports', 'notifications', 'roles', 'schedule', 'sheet', 'tasks', 'attachments', 'trips', 'tickets', 'companyTasks', 'transfers', 'payrun'] as const;
export type LazyNamespace = (typeof LAZY_NAMESPACES)[number];

export function isSupportedLocale(value: unknown): value is Locale {
  return typeof value === 'string' && (SUPPORTED_LOCALES as readonly string[]).includes(value);
}

export function directionOf(locale: Locale): Direction {
  return locale === 'ar' ? 'rtl' : 'ltr';
}

/** Numeral system: Western digits by default (design-system.md §2); a tenant setting may choose Arabic-Indic. */
export type Numerals = 'latn' | 'arab';
export const DEFAULT_NUMERALS: Numerals = 'latn';

/**
 * BCP 47 tag for Intl formatters. Always pins the numbering system, because `ar-SA`
 * would otherwise default to Arabic-Indic digits in most engines.
 */
export function intlLocaleTag(locale: Locale, numerals: Numerals = DEFAULT_NUMERALS): string {
  const region = locale === 'ar' ? 'ar-SA' : 'en-GB';
  return `${region}-u-nu-${numerals}`;
}
