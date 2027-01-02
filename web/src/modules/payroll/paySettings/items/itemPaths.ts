import type { PayItemKind } from '../../payrollTypes';
import { withGroup } from '../settingsGroup';

const TAB = { ALLOWANCE: 'allowances', ADDITION: 'additions', DEDUCTION: 'deductions' } as const satisfies Record<PayItemKind, string>;

/** The list of the items of one kind (T-0280 S2). */
export const itemsHref = (kind: PayItemKind) => `/admin/settings/pay-components?tab=${TAB[kind]}`;
/** The items that attendance, leave and violations work out: their form is of its own, with the fixed part of the formula. */
export const ATTENDANCE_ITEMS = ['OVERTIME', 'UNPAID_LEAVE', 'SICK_LEAVE_REDUCED', 'MISSING_PUNCH', 'LATE', 'EARLY_LEAVE', 'SHORT_HOURS', 'ABSENCE', 'DISCIPLINARY_DEDUCTION'] as const;
export type AttendanceCode = (typeof ATTENDANCE_ITEMS)[number];
export const isAttendanceItem = (code: string | null): code is AttendanceCode => ATTENDANCE_ITEMS.some((one) => one === code);
/** Its description in the list is short; the whole rule is a text of its own. */
export const hasLongRule = (code: AttendanceCode): code is 'OVERTIME' | 'MISSING_PUNCH' => code === 'OVERTIME' || code === 'MISSING_PUNCH';
/** The tab it stands on: overtime adds to the pay, the others take from it. */
export type AttendanceKind = 'ADDITION' | 'DEDUCTION';
export const attendanceKind = (code: AttendanceCode): AttendanceKind => (code === 'OVERTIME' ? 'ADDITION' : 'DEDUCTION');

/** The additions or the deductions as they are for one pay group; `group` empty: for the company. */
export const groupItemsHref = (kind: AttendanceKind, group: string) => withGroup(itemsHref(kind), group);
export const attendanceItemHref = (code: AttendanceCode, group: string) => `${groupItemsHref(attendanceKind(code), group)}&item=${code}`;
/** In place of a code in the address: one that is not there yet. Codes are in capitals. */
export const NEW_ITEM = 'new';
/** The page of one item, or of a new one. */
export const itemHref = (kind: PayItemKind, code: string) => `${itemsHref(kind)}&item=${encodeURIComponent(code)}`;

export const LOANS_HREF = '/admin/settings/pay-components?tab=loans';
/** The page of one type of loan by its id, or of a new one. */
export const loanTypeHref = (id: string) => `${LOANS_HREF}&item=${encodeURIComponent(id)}`;
