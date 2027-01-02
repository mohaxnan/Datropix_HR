import type { Schemas } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';
import type { Settlement } from '../eosTypes';

// Leaves that are not final yet when somebody is settled (T-0153). Which ones count and what they hold back is the server's
// (`eos/src/open_leaves.rs`); it never says the type of a leave, which can be private.

export type OpenLeave = Schemas['SettlementOpenLeave'];
export const openLeavesOf = (s: Pick<Settlement, 'open_leaves'>): readonly OpenLeave[] => s.open_leaves ?? [];

/** One that waits and makes the paid balance lower: the settlement is not sent before it is decided. */
export const holdsBalance = (leaves: readonly OpenLeave[]): boolean => leaves.some(({ held_x100, decided }) => held_x100 > 0 && !decided);

/** Why an open leave stops the sending. */
export const leaveStop = (failure: Pick<ApiFailure, 'details'>) =>
  (['LEAVE_NOT_APPLIED', 'OPEN_LEAVES_HOLD_BALANCE', 'OPEN_LEAVES_UNSEEN'] as const).find((code) => failure.details.some((detail) => detail.field === 'open_leaves' && detail.code === code)) ?? null;
