import type { Settlement } from '@/modules/eos/eosTypes';
import type { SettlementDifferenceInput, SettlementDifferenceLine } from '@/modules/eos/differences/differencesModel';
import type { EosDb } from './eosHandlers';
import { loanActor } from './loanMonths';

/**
 * The changed attendance days a settlement takes (T-0290, `SettlementDifferenceLine`): a test gives them, by settlement, with the amount
 * of the day in `priced` while its overtime waits. Synthetic only.
 */
export type MockDifference = SettlementDifferenceLine & { priced?: number };

export function differenceLine(work_date: string, patch: Partial<MockDifference> = {}): MockDifference {
  return { difference_id: `d9000000-0000-4000-8000-${work_date.replaceAll('-', '').padStart(12, '0')}`, work_date, month: work_date.slice(0, 7), cause: 'PUNCH', amount: 10_000, by_hand: null, state: 'TAKEN', choice: null, facts_key: 'k1', overtime_waiting_minutes: 0, overtime_offered_minutes: 0, ...patch };
}

/** What the calculation makes of them. */
export function differencesIn(db: EosDb, id: string | undefined) {
  const lines = (id ? db.differences.get(id) : undefined)?.map((line) => ({ ...line, priced: undefined })) ?? [];
  const sum = (sign: 1 | -1, among = lines.filter(({ state }) => state === 'TAKEN')) => among.reduce((all, { amount }) => all + Math.max(0, sign * (amount ?? 0)), 0);
  const open = lines.filter(({ state }) => state === 'OVERTIME_OPEN' || state === 'NOT_PRICED' || state === 'IN_REVIEW' || state === 'CHANGED');
  const [toPay, toTake] = [sum(1), sum(-1)];
  const paid: Settlement['lines'] = [];
  if (toPay > 0) paid.push({ code: 'ATTENDANCE_TO_PAY', kind: 'EARNING', amount: toPay, quantity: null, unit: null, rate: null });
  if (toTake > 0) paid.push({ code: 'ATTENDANCE_TO_TAKE', kind: 'DEDUCTION', amount: toTake, quantity: null, unit: null, rate: null });
  const fields: Partial<Settlement> = {
    attendance_lines: lines,
    attendance_to_pay: toPay,
    attendance_to_take: toTake,
    attendance_differences: open.length > 0 ? { count: open.length, to_pay: sum(1, open), to_take: -sum(-1, open), without_amount: open.filter(({ amount }) => amount === null).length, overtime_waiting_minutes: open.reduce((all, line) => all + line.overtime_waiting_minutes, 0) } : null,
  };
  return { fields, lines: paid, net: toPay - toTake, warnings: [...(open.length > 0 ? ['ATTENDANCE_DIFFERENCES_OPEN'] : []), ...(lines.some(({ state }) => state === 'CHANGED') ? ['ATTENDANCE_CHOICE_OUTDATED'] : []), ...(lines.some(({ state, by_hand }) => state === 'TAKEN' && by_hand) ? ['ATTENDANCE_OVERTIME_BY_HAND'] : [])] };
}

/** Null = chosen. */
export function chooseDifference(db: EosDb, s: Settlement, id: string, input: SettlementDifferenceInput): { status: 400 | 409; field: string; code: string } | null {
  const no = (status: 400 | 409, field: string, code: string) => ({ status, field, code });
  const line = db.differences.get(s.id)?.find(({ difference_id }) => difference_id === id);
  const reason = input.reason?.trim() || null;
  const minutes = input.accepted_minutes ?? null;
  if (!line) return no(409, 'difference_id', 'NOT_HERE');
  if (line.state === 'IN_REVIEW' || line.state === 'NOT_TAKEN_BACK') return no(409, 'difference_id', line.state);
  if (line.facts_key !== input.facts_key) return no(409, 'facts_key', 'DAY_CHANGED');
  const waiting = input.choice === 'TAKE' ? line.overtime_waiting_minutes : 0;
  if (waiting === 0 && minutes !== null) return no(400, 'accepted_minutes', 'NOT_ALLOWED');
  if (waiting > 0 && minutes === null) return no(400, 'accepted_minutes', 'REQUIRED');
  if (minutes !== null && (minutes < 0 || minutes > waiting)) return no(400, 'accepted_minutes', 'INVALID_VALUE');
  if (!reason && (input.choice === 'LEAVE_OUT' || (waiting > 0 && minutes !== line.overtime_offered_minutes))) return no(400, 'reason', 'REQUIRED');
  if (reason && ([...reason].length < 10 || [...reason].length > 300)) return no(400, 'reason', 'LENGTH');
  const amount = line.priced ?? line.amount;
  Object.assign(line, {
    choice: { choice: input.choice, accepted_minutes: minutes, reason, chosen_at: new Date().toISOString(), chosen_by: loanActor(db.loans) },
    amount,
    state: input.choice === 'LEAVE_OUT' ? 'LEFT_OUT' : amount === null ? 'NOT_PRICED' : 'TAKEN',
  });
  return null;
}
