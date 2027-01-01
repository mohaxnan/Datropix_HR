import type { PayItemKind } from '../../payrollTypes';

const TAB = { ALLOWANCE: 'allowances', ADDITION: 'additions', DEDUCTION: 'deductions' } as const satisfies Record<PayItemKind, string>;

/** The list of the items of one kind (T-0280 S2). */
export const itemsHref = (kind: PayItemKind) => `/admin/settings/pay-components?tab=${TAB[kind]}`;
/** The items that attendance and leave work out: their form is of its own, with the fixed part of the formula. */
export const ATTENDANCE_ITEMS = ['UNPAID_LEAVE', 'SICK_LEAVE_REDUCED', 'MISSING_PUNCH', 'LATE', 'EARLY_LEAVE', 'SHORT_HOURS', 'ABSENCE'] as const;
export type AttendanceCode = (typeof ATTENDANCE_ITEMS)[number];
export const isAttendanceItem = (code: string | null): code is AttendanceCode => ATTENDANCE_ITEMS.some((one) => one === code);

/** The deductions as they are for one pay group; `group` empty: for the company. */
export const deductionsHref = (group: string) => `${itemsHref('DEDUCTION')}${group ? `&group=${encodeURIComponent(group)}` : ''}`;
export const attendanceItemHref = (code: string, group: string) => `${deductionsHref(group)}&item=${code}`;
/** In place of a code in the address: one that is not there yet. Codes are in capitals. */
export const NEW_ITEM = 'new';
/** The page of one item, or of a new one. */
export const itemHref = (kind: PayItemKind, code: string) => `${itemsHref(kind)}&item=${encodeURIComponent(code)}`;
