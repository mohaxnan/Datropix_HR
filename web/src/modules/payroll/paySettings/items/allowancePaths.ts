/** The list of the allowances (T-0280 S2). */
export const ALLOWANCES_HREF = '/admin/settings/pay-components?tab=allowances';
/** In place of a code in the address: one that is not there yet. Codes are in capitals. */
export const NEW_ALLOWANCE = 'new';
/** The page of one allowance, or of a new one. */
export const allowanceHref = (code: string) => `${ALLOWANCES_HREF}&item=${encodeURIComponent(code)}`;
