import type { PayItemKind } from '../../payrollTypes';

const TAB = { ALLOWANCE: 'allowances', ADDITION: 'additions', DEDUCTION: 'deductions' } as const satisfies Record<PayItemKind, string>;

/** The list of the items of one kind (T-0280 S2). */
export const itemsHref = (kind: PayItemKind) => `/admin/settings/pay-components?tab=${TAB[kind]}`;
/** In place of a code in the address: one that is not there yet. Codes are in capitals. */
export const NEW_ITEM = 'new';
/** The page of one item, or of a new one. */
export const itemHref = (kind: PayItemKind, code: string) => `${itemsHref(kind)}&item=${encodeURIComponent(code)}`;
