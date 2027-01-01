import { ATTENDANCE_SOURCE_KEY } from '@/modules/settings/settingsModel';
import type { AttendanceCode } from './itemPaths';

export const MISSING_PUNCH_KEY = 'payroll.missing_punch_deduction';
/** What a company setting of a deduction holds while it is on. */
export const DEDUCTS = 'MINUTE_RATE';

/** The deductions whose switch for the company is a company setting (server: `item_switches::setting_key`). */
export const SWITCHED = { LATE: 'payroll.late_deduction', EARLY_LEAVE: 'payroll.early_leave_deduction', SHORT_HOURS: 'payroll.short_hours_deduction' } as const;
export type Switched = keyof typeof SWITCHED;
export const isSwitched = (code: string): code is Switched => code in SWITCHED;

/** The attendance setting that decides when an item is taken; none for leave. */
export const ruleKeyOf = (code: AttendanceCode): string | null => (isSwitched(code) ? SWITCHED[code] : code === 'ABSENCE' ? ATTENDANCE_SOURCE_KEY : null);
