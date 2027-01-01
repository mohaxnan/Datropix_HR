import type { usePayrollTranslation } from '../../usePayrollTranslation';
import { type Switched, isSwitched } from './attendanceRules';

// What the switch of an attendance deduction does, said before it is saved: in the question of the list and in the form.

type Translate = ReturnType<typeof usePayrollTranslation>['t'];

/** Only lateness and absence are taken from any source of attendance, the others from the confirmed sheet alone. */
export const reaches = (code: Switched | 'ABSENCE', source: unknown) => (code === 'LATE' || code === 'ABSENCE' ? source !== 'NONE' : source === 'CONFIRMED_SHEET');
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
  /** Where the runs take attendance from; undefined: not known. */
  source: unknown;
}

/** The switch of a pay group, or that of absence. */
export function switchEffects(t: Translate, { code, was, on, group, asCompany, source }: SwitchChange): string[] {
  const turn = (key: string, names: Record<string, string> = {}) => t(`paySettings.items.turn.${key}`, names);
  return [
    ...(on === undefined ? [] : [turn(on ? code : was ? 'offEffect.stays' : 'offEffect.nothing')]),
    ...(source !== undefined && !reaches(code, source) ? [t(reachesNot(code))] : []),
    group === null ? turn('everyone') : asCompany ? turn(on === undefined ? 'asCompanyUnknown' : on ? 'asCompanyOn' : 'asCompanyOff', { group }) : turn('onlyGroup', { group }),
    ...(group !== null && isSwitched(code) ? [turn('onlyGroupSheet')] : []),
    turn('reach.runs'),
  ];
}
