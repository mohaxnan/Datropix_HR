import { useCallback } from 'react';
import { useLocationSearch } from '@/app/router';

/** A page of the payroll settings about one pay group; `group` empty: about the company, or the first group. */
export const withGroup = (href: string, group: string | null): string => (group ? `${href}${href.includes('?') ? '&' : '?'}group=${encodeURIComponent(group)}` : href);

/** The step-by-step set-up of the pay components shows their tabs one after the other; the address says so. */
const SETUP = 'setup';
export const withSetup = (href: string): string => `${href}${href.includes('?') ? '&' : '?'}${SETUP}=1`;

/**
 * The pay group the payroll settings are about. The address is the only place that holds it: every tab, form and way back of a page
 * goes through `keep`, so what a select shows and what the next page changes are never two groups (q1152-1, q1152-6).
 */
export function useSettingsGroup(): { /** null = the address names none. */ group: string | null; /** The step-by-step set-up is open: forms and ways back stay in it. */ inSetup: boolean; keep: (href: string) => string; /** As `keep`, for an address that says itself which group it is about. */ stay: (href: string) => string } {
  const query = new URLSearchParams(useLocationSearch());
  const group = query.get('group') || null;
  const inSetup = query.has(SETUP);
  const stay = useCallback((href: string) => (inSetup ? withSetup(href) : href), [inSetup]);
  return { group, inSetup, stay, keep: useCallback((href: string) => stay(withGroup(href, group)), [group, stay]) };
}
