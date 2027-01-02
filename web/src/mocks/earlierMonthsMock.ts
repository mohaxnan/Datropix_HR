import type { AnsweredEarlierMonth, EarlierMonthAnswerInput, OwedEarlierMonth, Settlement } from '@/modules/eos/eosTypes';
import { loanActor } from './loanMonths';
import type { EosDb } from './eosHandlers';

/**
 * The months a leaver is still owed from before (T-0280 S7, `eos/src/earlier_months.rs`): a test gives them, by settlement. An
 * answer takes a month out of the owed ones; deleting its addition or cancelling the settlement opens it again. Synthetic only.
 */
export interface MockMonths {
  owed: OwedEarlierMonth[];
  answered: Array<Omit<AnsweredEarlierMonth, 'entry_amount'> & { was?: OwedEarlierMonth }>;
}

export function owedMonth(month: string, patch: Partial<OwedEarlierMonth> = {}): OwedEarlierMonth {
  return { month, state: 'UNDECIDED', amount: null, closed_run_id: 'a7000000-0000-4000-8000-000000000001', run_id: null, decision_id: null, ...patch };
}

const entriesOf = (db: EosDb, id: string) => db.byHand.get(id)?.entries ?? [];
const asks = (s: Settlement) => s.status !== 'CANCELLED' && !s.payment;

/** What a settlement read on its own says of them. */
export function monthsOf(db: EosDb, s: Settlement): { owed_months: OwedEarlierMonth[]; answered_months: AnsweredEarlierMonth[]; codes: string[] } {
  const held = db.months.get(s.id);
  const owed = held && asks(s) ? [...held.owed].sort((a, b) => a.month.localeCompare(b.month)) : [];
  const answered = (held?.answered ?? []).map((one) => ({ ...one, was: undefined, entry_amount: entriesOf(db, s.id).find(({ id }) => id === one.entry_id)?.amount ?? null }));
  const less = answered.some((one) => one.entry_id !== null && (one.entry_amount ?? 0) < answered.filter(({ entry_id }) => entry_id === one.entry_id).reduce((sum, { run_amount }) => sum + (run_amount ?? 0), 0));
  return { owed_months: owed, answered_months: answered, codes: [...(owed.length > 0 ? ['EARLIER_MONTH_OWED'] : []), ...(asks(s) && less ? ['EARLIER_MONTH_PAID_LESS'] : [])] };
}

const CODES = { UNDECIDED: 'EARLIER_MONTH_UNDECIDED', DECIDED_NOT_PAID: 'EARLIER_MONTH_NOT_PAID', RUN_NOT_LOCKED: 'EARLIER_MONTH_RUN_NOT_LOCKED' } as const;
/** The months that stop a step, as the server names them. */
export function monthsStop(db: EosDb, s: Settlement, step: 'send' | 'pay'): Array<{ field: string; code: string }> {
  return monthsOf(db, s)
    .owed_months.filter(({ state }) => step === 'pay' || state === 'UNDECIDED')
    .map((one) => ({ field: `owed_months.${one.month}`, code: CODES[one.state] }));
}

/** The months `entry` paid, or all of a cancelled settlement, are owed again. */
export function releaseMonths(db: EosDb, id: string, entry: string | null): void {
  const held = db.months.get(id);
  if (!held) return;
  const open = held.answered.filter((one) => one.entry_id !== null && (entry === null || one.entry_id === entry));
  held.answered = held.answered.filter((one) => !open.includes(one));
  held.owed.push(...open.map((one) => one.was ?? owedMonth(one.month)));
}

/** Null = answered. */
export function answerMonth(db: EosDb, s: Settlement, month: string, input: EarlierMonthAnswerInput): { status: 400 | 409; field: string; code: string } | null {
  const no = (status: 400 | 409, field: string, code: string) => ({ status, field, code });
  const reason = input.reason.trim();
  if ([...reason].length < 10 || [...reason].length > 300) return no(400, 'reason', 'LENGTH');
  if (s.status === 'CANCELLED') return no(409, 'status', 'CANCELLED');
  if (s.payment) return no(409, 'payment', 'ALREADY_PAID');
  const entry = entriesOf(db, s.id).find(({ id }) => id === input.entry_id);
  if (input.answer === 'IN_SETTLEMENT') {
    if (s.status !== 'DRAFT') return no(409, 'status', 'NOT_DRAFT');
    if (!input.entry_id) return no(400, 'entry_id', 'REQUIRED');
    if (!entry) return no(400, 'entry_id', 'NOT_FOUND');
    if (entry.kind !== 'ADDITION') return no(400, 'entry_id', 'NOT_AN_ADDITION');
  }
  const held = db.months.get(s.id) ?? { owed: [], answered: [] };
  const before = held.answered.find((one) => one.month === month);
  if (s.status !== 'DRAFT' && before?.entry_id) return no(409, 'status', 'NOT_DRAFT');
  const owed = held.owed.find((one) => one.month === month && one.state !== 'RUN_NOT_LOCKED');
  if (!before && !owed) return no(409, 'month', 'NOT_OWED');
  const me = loanActor(db.loans);
  if (before && !before.from_cancelled && before.answer === input.answer && before.entry_id === (entry?.id ?? null) && before.reason === reason && before.answered_by?.id === me?.id) return null;
  if ((before?.id ?? owed?.decision_id ?? null) !== (input.replaces ?? null)) return no(409, 'replaces', 'ANSWERED_MEANWHILE');
  const was = before?.was ?? owed;
  held.owed = held.owed.filter((one) => one !== owed);
  held.answered = [...held.answered.filter((one) => one !== before), { id: crypto.randomUUID(), month, answer: input.answer, entry_id: entry?.id ?? null, reason, answered_at: new Date().toISOString(), answered_by: me, from_cancelled: false, run_amount: was?.amount ?? before?.run_amount ?? null, was }].sort((a, b) => a.month.localeCompare(b.month));
  db.months.set(s.id, held);
  return null;
}
