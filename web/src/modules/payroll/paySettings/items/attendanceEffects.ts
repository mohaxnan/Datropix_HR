import type { usePayrollTranslation } from '../../usePayrollTranslation';
import { type Switched, isSwitched } from './attendanceRules';

// What the switch of an attendance deduction does, said before it is saved: in the question of the list and in the form.

type Translate = ReturnType<typeof usePayrollTranslation>['t'];

/** Why nothing is taken although it is on (`has_effect`): only lateness and absence are taken from any source of attendance. */
export const reachesNot = (code: Switched | 'ABSENCE') => (code === 'LATE' || code === 'ABSENCE' ? 'paySettings.items.waits.source' : 'paySettings.items.waits.sheet');

export interface SwitchChange {
  code: Switched | 'ABSENCE';
  /** Whether it is taken now, and after the change; undefined: nobody could read what the company does. */
  was: boolean;
  on: boolean | undefined;
  /** The name of the pay group; null: it is the switch of the company. */
  group: string | null;
  /** The group gives up its own switch. */
  asCompany?: boolean;
  /** False: nothing is taken from attendance for it here (`has_effect`); a server that does not say it is not read as that. */
  hasEffect: boolean | undefined;
  /** Where the runs take attendance from; undefined: not known. */
  source: unknown;
}

/**
 * The switch of a pay group, or that of absence. A confirmed sheet keeps what the company and the group said when it was
 * confirmed, for minutes and missing punches (server: `attendance::sheet::switches`).
 */
export function switchEffects(t: Translate, { code, was, on, group, asCompany, hasEffect, source }: SwitchChange): string[] {
  const turn = (key: string, names: Record<string, string> = {}) => t(`paySettings.items.turn.${key}`, names);
  return [
    ...(on === undefined ? [] : [turn(on ? code : was ? 'offEffect.stays' : 'offEffect.nothing')]),
    ...(hasEffect !== false ? [] : [t(reachesNot(code)), ...(group === null ? [t('paySettings.items.waits.groups')] : [])]),
    group === null ? turn('everyone') : asCompany ? turn(on === undefined ? 'asCompanyUnknown' : on ? 'asCompanyOn' : 'asCompanyOff', { group }) : turn('onlyGroup', { group }),
    ...(isSwitched(code) && hasEffect !== false && source !== 'LIVE' ? [turn('confirmedSheet')] : []),
    turn('reach.runs'),
  ];
}
