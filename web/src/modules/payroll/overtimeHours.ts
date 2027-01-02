import type { Payslip } from './payrollTypes';

// Overtime can be paid by hand outside the run (T-0280 S3o). The facts of a payslip count all of his hours; these rules say which
// of them are in the run.

type Facts = Payslip['facts'];
export type OutsideItem = NonNullable<Facts['outside_run']>[number];

/** What one person is to be paid by hand, and apart from it what was too much: one never lowers the other (s3m4-1). One amount = one code. */
export function byHandSums(items: ReadonlyArray<Pick<OutsideItem, 'code' | 'amount'>> | undefined): { toPay: number; excess: number } {
  const byCode = new Map<string, number>();
  for (const { code, amount } of items ?? []) byCode.set(code, (byCode.get(code) ?? 0) + amount);
  const sums = [...byCode.values()];
  return { toPay: sums.reduce((sum, amount) => sum + Math.max(0, amount), 0), excess: sums.reduce((sum, amount) => sum + Math.max(0, -amount), 0) };
}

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
