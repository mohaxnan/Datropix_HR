import { useCallback } from 'react';
import { useLocationSearch } from '@/app/router';

/** A page of the payroll settings about one pay group; `group` empty: about the company, or the first group. */
export const withGroup = (href: string, group: string | null): string => (group ? `${href}${href.includes('?') ? '&' : '?'}group=${encodeURIComponent(group)}` : href);

/**
 * The pay group the payroll settings are about. The address is the only place that holds it: every tab, form and way back of a page
 * goes through `keep`, so what a select shows and what the next page changes are never two groups (q1152-1, q1152-6).
 */
export function useSettingsGroup(): { /** null = the address names none. */ group: string | null; keep: (href: string) => string } {
  const group = new URLSearchParams(useLocationSearch()).get('group') || null;
  return { group, keep: useCallback((href: string) => withGroup(href, group), [group]) };
}
