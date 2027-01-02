import { PERMISSION } from '@/lib/permissions';
import { type HubCard, type SectionDef, sectionDef } from '@/modules/settings/settingsSections';
import { normalize } from '@/modules/settings/settingsSearch';
import { PAYROLL_PATHS } from '../paths';

// The menu of the settings (T-0280). Pure: no React, no client.

export type PayPart = 'groups' | 'components' | 'eos' | 'insurance' | 'attendance';

/** `key`: the text `payroll:paySettings.menu.<key>`, its search words `…menu.words.<key>`. */
export interface MenuItem {
  key: string;
  href: string;
  /** The payroll part this entry opens; none = a page outside of the payroll settings. */
  part?: PayPart;
}

const S = '/admin/settings';

/** The part the page belongs to: its entry is marked. */
export function partOf(path: string): PayPart | null {
  if (/^\/payroll\/(pay-groups|calculation-settings)(\/|$)/.test(path)) return 'groups';
  const slug = /^\/admin\/settings\/([a-z-]+)/.exec(path)?.[1];
  return slug === 'pay-components' ? 'components' : slug === 'eos' ? 'eos' : slug === 'social-insurance' ? 'insurance' : slug === 'payroll' ? 'attendance' : null;
}

/**
 * The payroll entries this reader may open. A part without a page (electronic payment) has no entry. `byRole`: he is a payroll
 * manager of a pay group and nothing more, and reads the social insurance of its people.
 */
export function payItems(can: (code: string) => boolean, byRole = false): MenuItem[] {
  const any = (card: HubCard) => sectionDef(card)?.readCodes.some(can) ?? false;
  return [
    ...(can(PERMISSION.payrollRunRead) ? [{ key: 'groups', href: PAYROLL_PATHS.payGroups, part: 'groups' as const }] : []),
    // Who may read the loan policy and nothing else of payroll has it there.
    ...(any('PAY_COMPONENTS') || any('LOANS') ? [{ key: 'components', href: `${S}/pay-components`, part: 'components' as const }] : []),
    ...(any('EOS') ? [{ key: 'eos', href: `${S}/eos`, part: 'eos' as const }] : []),
    ...(any('PAY_COMPONENTS') || byRole ? [{ key: 'insurance', href: `${S}/social-insurance`, part: 'insurance' as const }] : []),
    ...(any('PAYROLL') ? [{ key: 'attendancePolicies', href: `${S}/payroll`, part: 'attendance' as const }] : []),
  ];
}

/** A page of the settings under one of the other entries; `label`: a key of the admin texts. */
export interface MenuPage {
  label: string;
  href: string;
}
export interface MenuEntry extends MenuItem {
  pages: readonly MenuPage[];
}

/** A card of the settings home, or one of its lists. */
type Ref = HubCard | readonly [HubCard, string];
const BASICS: ReadonlyArray<[string, readonly Ref[]]> = [
  [
    'company',
    ['COMPANY', 'GENERAL', 'CALENDAR', 'ORG', 'POSITIONS', ['ORG', 'work_locations'], ['ORG', 'areas'], ['ORG', 'business_units'], ['ORG', 'grades'], 'DISCIPLINE', ['DISCIPLINE', 'violation_types']],
  ],
  ['people', [['ORG', 'employee_fields'], ['ORG', 'employee_groups'], ['ORG', 'prehire_form'], ['CUSTODY', 'custody_types']]],
  ['requests', ['REQUEST_TYPES', ['TASK_RULES', 'company_tasks'], 'TASK_RULES', ['TASK_RULES', 'exit_plans'], 'LETTERS', 'ALERTS', ['ALERTS', 'alert_schedule'], ['ALERTS', 'email'], ['ALERTS', 'email_log']]],
  ['access', ['ROLES', ['ROLES', 'role_lookup'], ['ROLES', 'role_compare'], 'USERS', 'SECURITY', 'AUDIT']],
];
const HR: ReadonlyArray<[string, readonly Ref[]]> = [
  ['attendance', ['ATTENDANCE', 'PATTERNS', ['ATTENDANCE', 'time_policies'], ['ATTENDANCE', 'punch_places'], ['ATTENDANCE', 'special_cases']]],
  ['leave', ['LEAVE', ['LEAVE', 'leave_types'], ['LEAVE', 'leave_entitlements'], ['LEAVE', 'holidays']]],
];

/** The other settings with their pages: only those the server lists for this reader (`GET /v1/settings/hub`). */
export function otherItems(sections: ReadonlySet<string>, can: (code: string) => boolean): { basics: MenuEntry[]; hr: MenuEntry[] } {
  function pageOf(ref: Ref): MenuPage[] {
    const [card, id] = typeof ref === 'string' ? [ref] : ref;
    const def: SectionDef | undefined = sections.has(card) ? sectionDef(card) : undefined;
    if (!def) return [];
    if (!id) return [{ label: `hub.section.${card}`, href: def.href }];
    return def.links.filter((link) => link.id === id && (!link.needs || can(link.needs))).map(({ href }) => ({ label: `hub.link.${id}`, href }));
  }
  const items = (list: typeof BASICS) =>
    list.flatMap(([key, refs]): MenuEntry[] => {
      const pages = refs.flatMap(pageOf);
      return pages[0] ? [{ key, href: pages[0].href, pages }] : [];
    });
  return { basics: items(BASICS), hr: items(HR) };
}

/** The page of the menu that is open: the longest address that covers it; a tab in the address counts too. */
export function openPage(entries: readonly MenuEntry[], path: string, search: string): string | null {
  const shown = path.replace(/\/+$/, '');
  const asked = new URLSearchParams(search);
  const covering = entries.flatMap(({ pages }) => pages).filter(({ href }) => {
    const [at = '', query = ''] = href.split('?');
    return (shown === at || shown.startsWith(`${at}/`)) && [...new URLSearchParams(query)].every(([name, value]) => asked.get(name) === value);
  });
  return covering.reduce<string | null>((best, { href }) => (best === null || href.length > best.length ? href : best), null);
}

/** The word without the article and the ending of one or several, so that `إجازة` finds `الإجازات`. Too short a rest finds too much. */
function stem(word: string): string {
  const rest = word.replace(/^ال/, '').replace(/(ات|ه)$/, '');
  return rest.length >= 3 ? rest : word;
}

/** Every word of the search stands in the name of the entry or in its search words. */
export function matches(query: string, ...texts: readonly string[]): boolean {
  const text = normalize(texts.join(' '));
  return normalize(query).split(' ').every((word) => text.includes(word) || text.includes(stem(word)));
}
