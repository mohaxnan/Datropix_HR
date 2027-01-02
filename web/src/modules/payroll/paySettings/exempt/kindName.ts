import type { ExemptionKind } from './exemptModel';

/** The name of a kind in the texts of the schedule: the page of special cases says it in the same words. */
export const KIND_NAME = { DEDUCTION_EXEMPT: 'special.noDeductions', PUNCH_EXEMPT: 'special.exempt' } as const satisfies Record<ExemptionKind, string>;
