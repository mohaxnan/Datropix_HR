import type { ApiFailure } from '@/lib/apiResult';
import { parseDays, parseSar } from '../payrollModel';
import type { CourtDecisionInput, PayrollRun, RunEntry, RunEntryInput, StopEntry } from '../payrollTypes';
import { shiftMonth } from '@/modules/leave/leaveModel';
import { isOpenRun } from '../entryMonth';
import { toLatinDigits } from '@/lib/digits';

// What stops a calculated run from being sent, and what HR can do about it (T-0229). The system changes nothing itself.

const about = (failure: ApiFailure, code: string) => failure.details.some((detail) => detail.field === 'run' && detail.code === code);
/** 409 of sending: {@link SendingStop}s say who and why. */
export const isSendingStopped = (failure: ApiFailure) => about(failure, 'SENDING_STOPPED');
/** 409 of the lock: a court decision was ended after the run was sent; the run is open again. */
export const isOverHalfAtLock = (failure: ApiFailure) => about(failure, 'DEDUCTIONS_OVER_HALF');

// --- an entry: a part now, the rest in a later month ------------------------------------------------

/**
 * What could stay of this entry so that `overBy` waits: halalas, or whole days for an entry in days. Only a number to
 * start from, when this entry alone is changed; 0 = all of it would have to wait.
 */
export function couldStay({ amount, days }: Pick<StopEntry, 'amount' | 'days'>, overBy: number): number {
  const stays = Math.max(0, amount - overBy);
  if (!days) return stays;
  return amount > 0 ? Math.floor((stays * days) / amount) : 0;
}

/** The part typed to stay, or why it can't be. It is less than the whole, and more than nothing. */
export function partOf(entry: Pick<RunEntry, 'amount' | 'days'>, typed: string): { stays: number } | { error: string } {
  if (!typed.trim()) return { error: 'form.required' };
  const stays = entry.days ? parseDays(typed) : parseSar(typed);
  if (stays === null) return { error: entry.days ? 'entries.error.days' : 'form.amount' };
  return stays < (entry.days ?? entry.amount ?? 0) ? { stays } : { error: 'move.error.notLess' };
}

/** The same item with what does not stay, for the later month. Its consent date stays behind: that was for the whole amount. */
export function restOf(entry: RunEntry, stays: number): RunEntryInput {
  const { employee_id, kind, code, days, amount, note } = entry;
  return days ? { employee_id, kind, days: days - stays, note } : { employee_id, kind, code, amount: (amount ?? 0) - stays, note };
}

/** The open runs after this one, the nearest first, and the next month that has no run yet. */
export function laterMonths(run: Pick<PayrollRun, 'legal_entity_id' | 'month'>, runs: readonly PayrollRun[]): { open: PayrollRun[]; next: string } {
  const later = runs.filter((one) => one.legal_entity_id === run.legal_entity_id && one.month > run.month).sort((a, b) => a.month.localeCompare(b.month));
  let next = shiftMonth(run.month, 1);
  while (later.some((one) => one.month === next)) next = shiftMonth(next, 1);
  return { open: later.filter(isOpenRun), next };
}

// --- a court decision -------------------------------------------------------------------------------

export interface CourtValues {
  reference: string;
  decided_on: string;
  unit: 'AMOUNT' | 'SHARE';
  amount: string;
  share: string;
}
export type CourtErrors = Partial<Record<keyof CourtValues, string>>;
export const REFERENCE_MAX = 120;

/** "62.5" → 6250 basis points; null when it is not more than half and at most all of the wage. */
export function parseShare(text: string): number | null {
  const match = /^(\d{1,3})(?:[.٫](\d{1,2}))?$/.exec(toLatinDigits(text).replace(/[%٪\s]/g, ''));
  if (!match) return null;
  const bp = Number(match[1]) * 100 + Number((match[2] ?? '').padEnd(2, '0'));
  return bp > 5000 && bp <= 10_000 ? bp : null;
}

export function validateCourt(values: CourtValues, today: string): { errors: CourtErrors; body?: CourtDecisionInput } {
  const errors: CourtErrors = {};
  const reference = values.reference.trim();
  if (!reference) errors.reference = 'form.required';
  else if ([...reference].length > REFERENCE_MAX) errors.reference = 'form.tooLong';
  if (!values.decided_on) errors.decided_on = 'form.required';
  else if (values.decided_on > today) errors.decided_on = 'court.error.future';
  const amount = values.unit === 'AMOUNT' ? parseSar(values.amount) : null;
  const share = values.unit === 'SHARE' ? parseShare(values.share) : null;
  if (values.unit === 'AMOUNT' && amount === null) errors.amount = values.amount.trim() ? 'form.amount' : 'form.required';
  if (values.unit === 'SHARE' && share === null) errors.share = values.share.trim() ? 'court.error.share' : 'form.required';
  if (Object.keys(errors).length > 0) return { errors };
  return { errors, body: { reference, decided_on: values.decided_on, ...(values.unit === 'AMOUNT' ? { month_amount: amount } : { share_bp: share }) } };
}

/** What the server refuses, under its field; `whole` = it is about the person. */
export function courtServerErrors(details: ApiFailure['details']): { errors: CourtErrors; whole: string | null } {
  const errors: CourtErrors = {};
  let whole: string | null = null;
  for (const { field, code } of details) {
    if (code === 'OWN_PAYSLIP') whole = 'court.error.own';
    else if (code === 'DECISION_IN_FORCE') whole = 'court.error.inForce';
    else if (field === 'reference') errors.reference = code === 'TOO_LONG' ? 'form.tooLong' : 'form.required';
    else if (field === 'decided_on') errors.decided_on = 'court.error.future';
    else if (field === 'month_amount') errors.amount = 'form.amount';
    else if (field === 'share_bp') errors.share = 'court.error.share';
  }
  return { errors, whole };
}
