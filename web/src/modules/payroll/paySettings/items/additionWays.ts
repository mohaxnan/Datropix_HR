import type { Schemas } from '@datropix/api-client';
import type { AttendanceItem, EntryPaymentWay, PayItemSetting, PayItemSettingInput } from '../../payrollTypes';
import type { Ways } from './WaysFields';

// How an addition, or overtime (S3o), reaches the employee (T-0280 S3f, server `payroll::entry_ways`): with the salary, or by hand outside the run.

export type AdditionWays = Ways<EntryPaymentWay>;

export const ALL_WAYS: readonly EntryPaymentWay[] = ['IN_RUN', 'OUTSIDE_RUN'];
/** What every addition has until somebody states something. */
export const START_WAYS: AdditionWays = { ways: ['IN_RUN'], default: 'IN_RUN' };

/** The single ways of what the server calls a payment way. */
export const waysOf = (way: Schemas['PaymentWay'] | undefined): readonly EntryPaymentWay[] => (way === 'BOTH' ? ALL_WAYS : way === 'OUTSIDE_RUN' ? ['OUTSIDE_RUN'] : ['IN_RUN']);

/** The ways in force: of a setting, also where they are the company's, or of a name an entry can have. */
export const waysInForce = (setting: { default_payment_way?: EntryPaymentWay; payment_way?: PayItemSetting['payment_way'] }): AdditionWays => {
  const ways = waysOf(setting.payment_way);
  return { ways, default: setting.default_payment_way ?? ways[0]! };
};

/** The ways that can be chosen here; a new addition takes what every addition takes. */
export const offeredWays = (setting: Pick<PayItemSetting, 'offered_payment_ways' | 'payment_way'> | null): readonly EntryPaymentWay[] =>
  setting ? ALL_WAYS.filter((way) => [...setting.offered_payment_ways, setting.payment_way].some((offer) => waysOf(offer).includes(way))) : ALL_WAYS;

export const sameWays = (a: AdditionWays | null, b: AdditionWays | null) => a === b || (a !== null && b !== null && a.default === b.default && a.ways.length === b.ways.length && a.ways.every((way) => b.ways.includes(way)));

/** What is stated; null: nothing, so the company's, or the start value, is in force. */
export const waysInput = (ways: AdditionWays | null): Pick<PayItemSettingInput, 'payment_way' | 'default_payment_way'> =>
  ways ? { payment_way: ways.ways.length > 1 ? 'BOTH' : ways.default, default_payment_way: ways.default } : { payment_way: null };

/** What is stated of the overtime here; null: nothing, so a pay group follows the company. The company always has one. */
export const statedWays = (item: AttendanceItem): AdditionWays | null => (item.pay_group_id && item.payment_way_inherited ? null : waysInForce(item));
/** The server lets the way of this item be chosen (T-0280 S3o). */
export const choosesWay = (item: AttendanceItem): boolean => (item.offered_payment_ways?.length ?? 0) > 1;
