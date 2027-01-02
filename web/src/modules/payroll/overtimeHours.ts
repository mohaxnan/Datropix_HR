import type { Payslip } from './payrollTypes';

// Overtime can be paid by hand outside the run (T-0280 S3o). The facts of a payslip count all of his hours; these rules say which
// of them are in the run.

type Facts = Payslip['facts'];
export type OutsideItem = NonNullable<Facts['outside_run']>[number];

/** The overtime of this month that is paid by hand, with its hours; null: none. */
export const outsideOvertime = (facts: Pick<Facts, 'outside_run'> | undefined): OutsideItem | null => facts?.outside_run?.find(({ code }) => code === 'OVERTIME') ?? null;

/** Overtime, or a later change of that of an earlier month: nobody entered it as an amount, so only his details say where it is from. */
export const isOutsideOvertime = ({ code }: Pick<OutsideItem, 'code'>): boolean => code === 'OVERTIME' || code.startsWith('ATTENDANCE_DIFFERENCE');

/** Minutes the run pays, from the attendance sheet and entered, and those paid by hand. */
export function overtimeMinutes(facts: Pick<Facts, 'outside_run' | 'overtime_minutes' | 'attendance'>): { sheet: number; entered: number; byHand: number } {
  const sheet = facts.attendance?.overtime_minutes ?? 0;
  const byHand = outsideOvertime(facts)?.minutes ?? 0;
  const sheetByHand = facts.attendance?.rates?.overtime_by_hand ? sheet : 0;
  return { sheet: sheet - sheetByHand, entered: Math.max(0, facts.overtime_minutes - Math.max(0, byHand - sheetByHand)), byHand };
}
