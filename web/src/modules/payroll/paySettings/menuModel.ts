import { PERMISSION } from '@/lib/permissions';
import { type HubCard, sectionDef } from '@/modules/settings/settingsSections';
import { normalize } from '@/modules/settings/settingsSearch';
import { PAYROLL_PATHS } from '../paths';

// The menu of the payroll settings (T-0280 S1). Pure: no React, no client.

export type PayPart = 'groups' | 'components' | 'eos' | 'attendance';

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
  return slug === 'pay-components' ? 'components' : slug === 'eos' ? 'eos' : slug === 'payroll' ? 'attendance' : null;
}

/** The payroll entries this reader may open. A part without a page (electronic payment) has no entry. */
export function payItems(can: (code: string) => boolean): MenuItem[] {
  const any = (card: HubCard) => sectionDef(card)?.readCodes.some(can) ?? false;
  return [
    ...(can(PERMISSION.payrollRunRead) ? [{ key: 'groups', href: PAYROLL_PATHS.payGroups, part: 'groups' as const }] : []),
    // The company's own names come first; who may not change them starts at the insurance rates.
    ...(any('PAY_COMPONENTS')
      ? [{ key: 'components', href: can(PERMISSION.payrollRunManage) ? `${S}/pay-components?tab=additions` : `${S}/pay-components`, part: 'components' as const }]
      : []),
    ...(any('EOS') ? [{ key: 'eos', href: `${S}/eos`, part: 'eos' as const }] : []),
    ...(any('PAYROLL') ? [{ key: 'attendancePolicies', href: `${S}/payroll`, part: 'attendance' as const }] : []),
  ];
}

const BASICS: ReadonlyArray<[string, readonly HubCard[]]> = [
  ['company', ['COMPANY']],
  ['people', ['ORG', 'POSITIONS']],
  ['requests', ['REQUEST_TYPES']],
  ['access', ['ROLES', 'USERS', 'SECURITY']],
];
const HR: ReadonlyArray<[string, readonly HubCard[]]> = [
  ['attendance', ['ATTENDANCE']],
  ['leave', ['LEAVE']],
];

/** The other settings, each to its page of today: only those the server lists for this reader (`GET /v1/settings/hub`). */
export function otherItems(sections: ReadonlySet<string>): { basics: MenuItem[]; hr: MenuItem[] } {
  const items = (list: typeof BASICS) =>
    list.flatMap(([key, cards]) => {
      const card = cards.find((one) => sections.has(one));
      const href = card ? sectionDef(card)?.href : undefined;
      return href ? [{ key, href }] : [];
    });
  return { basics: items(BASICS), hr: items(HR) };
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
