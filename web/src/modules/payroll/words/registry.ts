import { type Locale, SUPPORTED_LOCALES } from '@datropix/i18n';
import type { i18n as I18nInstance } from 'i18next';
import type { Words } from './table';

type Part = Record<Locale, Words>;

const parts: Part[] = [];
/** By their store: `useTranslation()` gives every caller an object of its own around the same i18next. */
const stores = new Map<I18nInstance['store'], I18nInstance>();

function put(i18n: I18nInstance, part: Part): void {
  // Deep: a group may be spread over parts (`paySettings`).
  for (const locale of SUPPORTED_LOCALES) i18n.addResourceBundle(locale, 'payroll', part[locale], true, true);
}

/** A part of the payroll words has arrived with a page: every i18next that shows payroll words gets it at once. */
export function addPayrollWords(part: Part): void {
  parts.push(part);
  for (const i18n of stores.values()) put(i18n, part);
}

/** Gives an i18next the parts that are here, once; later parts follow by themselves. */
export function registerPayrollWords(i18n: I18nInstance): void {
  if (stores.has(i18n.store)) return;
  stores.set(i18n.store, i18n);
  for (const part of parts) put(i18n, part);
}
