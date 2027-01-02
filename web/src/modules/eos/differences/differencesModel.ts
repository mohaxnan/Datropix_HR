import type { Schemas } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';
import type { Settlement } from '../eosTypes';

// The changed attendance days of a leaver in his settlement (T-0290): what no run has any more is paid or deducted here, unless HR leaves
// it out with a reason. The rules and the amounts are the server's.

export type SettlementDifferenceLine = Schemas['SettlementDifferenceLine'];
export type SettlementDifferenceInput = Schemas['SettlementDifferenceInput'];
export type DifferenceChoice = Schemas['SettlementDifferenceChoice'];

export const REASON_MIN = 10;
export const REASON_MAX = 300;
/** The warnings that stand on the card of these days. */
export const DIFFERENCE_WARNINGS: readonly string[] = ['ATTENDANCE_CHOICE_OUTDATED', 'ATTENDANCE_DIFFERENCES_CHANGED', 'ATTENDANCE_OVERTIME_BY_HAND'];
/** Left to do after the settlement too: what is paid by hand is never in it. */
export const shownDifferenceWarnings = (s: Settlement) => DIFFERENCE_WARNINGS.filter((code) => s.warnings.includes(code) && (s.status === 'DRAFT' || code === 'ATTENDANCE_OVERTIME_BY_HAND'));

export const linesOf = (s: Settlement): SettlementDifferenceLine[] => s.attendance_lines ?? [];
export const takenOf = (s: Settlement): SettlementDifferenceLine[] => linesOf(s).filter(({ state }) => state === 'TAKEN');

/**
 * What is or may be in his favour and is not counted as a difference: the paper he signs names it. `amount` null: not calculated. Nothing about what
 * is against him, which he is not asked for here.
 */
export const outsideOf = (s: Settlement): { line: SettlementDifferenceLine; amount: number | null; byHand: number; waiting: number }[] =>
  linesOf(s).flatMap((line) => {
    const byHand = Math.max(0, line.by_hand ?? 0);
    const inNet = line.state === 'TAKEN';
    const amount = inNet || line.state === 'NOT_TAKEN_BACK' ? 0 : line.amount === null ? null : Math.max(0, line.amount);
    const waiting = inNet || line.state === 'NOT_TAKEN_BACK' ? 0 : line.overtime_waiting_minutes;
    return amount === 0 && byHand === 0 && waiting === 0 ? [] : [{ line, amount, byHand, waiting }];
  });

/** What can be chosen about a day: nothing while its sheet is in review or the company takes nothing back; without an amount only to leave it out. */
export function choicesFor({ state }: SettlementDifferenceLine): readonly DifferenceChoice[] {
  if (state === 'IN_REVIEW' || state === 'NOT_TAKEN_BACK') return [];
  return state === 'NOT_PRICED' ? ['LEAVE_OUT'] : ['TAKE', 'LEAVE_OUT'];
}

export interface ChoiceValues {
  choice: DifferenceChoice | '';
  minutes: string;
  reason: string;
}
export type ChoiceErrors = Partial<Record<'choice' | 'accepted_minutes' | 'reason', string>>;

/** The minutes are asked for when overtime of the day waits and the day is taken. */
export const asksMinutes = (line: SettlementDifferenceLine, choice: ChoiceValues['choice']) => choice === 'TAKE' && line.overtime_waiting_minutes > 0;
const minutesOf = (typed: string) => (/^\d{1,5}$/.test(typed.trim()) ? Number(typed.trim()) : null);
/** To leave it out, or to accept other overtime than was offered. */
export const needsReason = (line: SettlementDifferenceLine, { choice, minutes }: ChoiceValues) =>
  choice === 'LEAVE_OUT' || (asksMinutes(line, choice) && minutesOf(minutes) !== line.overtime_offered_minutes);

export function checkChoice(line: SettlementDifferenceLine, values: ChoiceValues): { errors: ChoiceErrors; body: SettlementDifferenceInput | null } {
  const errors: ChoiceErrors = {};
  const minutes = asksMinutes(line, values.choice) ? minutesOf(values.minutes) : null;
  const reason = needsReason(line, values) ? values.reason.trim() : '';
  const size = [...reason].length;
  if (!values.choice) errors.choice = 'form.required';
  if (asksMinutes(line, values.choice) && (minutes === null || minutes > line.overtime_waiting_minutes)) errors.accepted_minutes = values.minutes.trim() ? 'differences.minutesRange' : 'form.required';
  if (!errors.accepted_minutes && needsReason(line, values) && (size < REASON_MIN || size > REASON_MAX)) errors.reason = size === 0 ? 'form.required' : 'differences.reasonLength';
  return Object.keys(errors).length > 0 || !values.choice ? { errors, body: null } : { errors, body: { choice: values.choice, accepted_minutes: minutes, reason: reason || null, facts_key: line.facts_key } };
}

/** What was sent is what stands, and for the same day. */
export const stands = (now: Settlement, id: string, sent: SettlementDifferenceInput): boolean =>
  linesOf(now).some(
    ({ difference_id, facts_key, choice }) =>
      difference_id === id && facts_key === sent.facts_key && choice?.choice === sent.choice && choice.reason === (sent.reason ?? null) && choice.accepted_minutes === (sent.accepted_minutes ?? null),
  );

/** Why these days stop sending. Payroll works on a run with them: the same again in a moment. */
export const differenceStop = (failure: Pick<ApiFailure, 'details'>) =>
  failure.details.some((detail) => detail.field === 'month' && detail.code === 'PAYROLL_BUSY') ? 'PAYROLL_BUSY' as const :
  (['ATTENDANCE_CHOICE_OUTDATED', 'ATTENDANCE_LINES_CHANGED'] as const).find((code) => failure.details.some((detail) => detail.field === 'attendance_lines' && detail.code === code)) ?? null;
