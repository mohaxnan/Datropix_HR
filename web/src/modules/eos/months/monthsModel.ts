import type { ApiFailure } from '@/lib/apiResult';
import type { AnsweredEarlierMonth, EarlierMonthAnswerInput, Settlement, SettlementEntry } from '../eosTypes';

// The months a leaver is still owed from before (T-0280 S7): he joined in a month whose payroll run was locked without him.
// The rules are the server's (`eos/src/earlier_months.rs`).

export const MONTH_REASON_MIN = 10;
export const MONTH_REASON_MAX = 300;
/** The warnings that stand on the card of these months. */
export const MONTH_WARNINGS: readonly string[] = ['EARLIER_MONTH_OWED', 'EARLIER_MONTH_PAID_LESS'];

export const owedOf = (s: Settlement) => s.owed_months ?? [];
export const answeredOf = (s: Settlement) => s.answered_months ?? [];
/** The additions that can pay a month: one for an approved trip or ticket pays that and nothing else. */
export const additionsOf = (s: Settlement): SettlementEntry[] => (s.entries ?? []).filter(({ kind, request }) => kind === 'ADDITION' && !request);

/** Once it is sent, the addition that pays a month is paid with it: that answer stays. Nothing changes after the payment. */
export const mayAnswerAgain = (s: Settlement, one: AnsweredEarlierMonth): boolean => s.status !== 'CANCELLED' && !s.payment && (s.status === 'DRAFT' || one.answer === 'PAID_OUTSIDE');

/** The months an addition pays here, and so are owed again without it; without one, those of every addition. */
export const paidBy = (s: Settlement, entryId?: string): string[] => answeredOf(s).filter((one) => one.entry_id !== null && !one.from_cancelled && (!entryId || one.entry_id === entryId)).map(({ month }) => month);

export const stands = (now: Settlement, month: string, sent: EarlierMonthAnswerInput): boolean =>
  answeredOf(now).some((one) => one.month === month && !one.from_cancelled && one.answer === sent.answer && one.entry_id === (sent.entry_id ?? null) && one.reason === sent.reason);

export type Moved =
  | { kind: 'ANSWERED'; answer: AnsweredEarlierMonth }
  /** Somebody decided that a run pays it. */
  | { kind: 'RUN_PAYS'; amount: number | null }
  /** Nobody's answer stands any more: it was taken back. */
  | { kind: 'TAKEN_BACK' }
  | { kind: 'NOT_OPEN' }
  /** The settlement still says what it said before: it could not be read again. */
  | { kind: 'UNREAD' };
/** What stands for a month after an answer was refused because something else than `replaced` stands there. */
export function standsNow(s: Settlement, month: string, replaced: string | null): Moved {
  const answer = answeredOf(s).find((one) => one.month === month);
  if (answer) return answer.id === replaced ? { kind: 'UNREAD' } : { kind: 'ANSWERED', answer };
  const owed = owedOf(s).find((one) => one.month === month);
  if (!owed) return { kind: 'NOT_OPEN' };
  if (owed.decision_id === replaced) return { kind: 'UNREAD' };
  return owed.state === 'UNDECIDED' ? { kind: 'TAKEN_BACK' } : { kind: 'RUN_PAYS', amount: owed.amount };
}

/** What also sends an approved settlement back to a draft: with one of them it is not known that a month did. */
const OTHER_REASONS: readonly string[] = ['LOANS_CHANGED', 'LOAN_PAYOUT_IN_PAYROLL', 'CUSTODY_CHANGED', 'WAGE_CHANGED', 'LEAVE_BALANCE_CHANGED', 'LEAVE_WAITING', 'ATTENDANCE_DIFFERENCES_CHANGED', 'SALARY_CHANGED'];
/** A draft whose approval did not confirm it, because a month had become open meanwhile. A run that is not locked stops only the payment. */
export const stoppedByMonth = (s: Settlement): boolean =>
  s.status === 'DRAFT' && owedOf(s).some(({ state }) => state !== 'RUN_NOT_LOCKED') && !s.warnings.some((code) => OTHER_REASONS.includes(code));

/** What an open month stops, by where the settlement stands. */
export const stageOf = (s: Settlement): 'draft' | 'waiting' | 'approved' => (s.status === 'DRAFT' ? 'draft' : s.status === 'PENDING_APPROVAL' ? 'waiting' : 'approved');

export type MonthStop = 'EARLIER_MONTH_UNDECIDED' | 'EARLIER_MONTH_NOT_PAID' | 'EARLIER_MONTH_RUN_NOT_LOCKED';
const STOPS: readonly MonthStop[] = ['EARLIER_MONTH_UNDECIDED', 'EARLIER_MONTH_NOT_PAID', 'EARLIER_MONTH_RUN_NOT_LOCKED'];
/** Why a month stops sending, approving or paying; what can be answered here comes first. */
export const monthStop = (failure: Pick<ApiFailure, 'details'>): MonthStop | null => STOPS.find((code) => failure.details.some((detail) => detail.code === code)) ?? null;
