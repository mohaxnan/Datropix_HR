import { monthRange } from '@/modules/leave/leaveModel';
import { TIME_PATHS } from '@/modules/time/paths';
import type { PayrollRun, RunAttendance } from './payrollTypes';

type Sheet = Pick<RunAttendance['sheets'][number], 'legal_entity_id' | 'pay_group_id'>;
type Run = Pick<PayrollRun, 'legal_entity_id' | 'month' | 'pay_group_id' | 'attendance_window'>;

/** The group whose own sheet the run reads: its days are not those of the calendar month (T-0288). Null = the sheet of the legal entity. */
export function sheetGroupOf({ month, pay_group_id: group, attendance_window: days }: Run): string | null {
  if (!group || !days) return null;
  const whole = monthRange(month);
  return days.from === whole.from && days.to === whole.to ? null : group;
}

/** The sheet of a run when nothing else names it. */
export const runSheetPath = (run: Run): string => TIME_PATHS.sheet(run.legal_entity_id, run.month, sheetGroupOf(run));

/** One link for each sheet of a run (somebody moved in the month: more than one), else the run's own. */
export function sheetLinks(run: Run, sheets: readonly Sheet[]): { key: string; href: string; entity: string; group: string | null }[] {
  const wanted: readonly Sheet[] = sheets.length > 0 ? sheets : [{ legal_entity_id: run.legal_entity_id, pay_group_id: sheetGroupOf(run) }];
  return wanted.map(({ legal_entity_id: entity, pay_group_id: id }) => {
    const group = id ?? null;
    return { key: `${entity}|${group ?? ''}`, href: TIME_PATHS.sheet(entity, run.month, group), entity, group };
  });
}
