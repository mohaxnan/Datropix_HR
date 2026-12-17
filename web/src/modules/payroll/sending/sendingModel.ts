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
export function restOf(entry: RunEntry, stays: number, note: string | null = entry.note): RunEntryInput {
  const { employee_id, kind, code, days, amount } = entry;
  return days ? { employee_id, kind, days: days - stays, note } : { employee_id, kind, code, amount: (amount ?? 0) - stays, note };
}

// --- a split or move that stopped half-way (q546-1, q546-2) ------------------------------------------
//
// The two steps are two calls. The note (for HR only, never on a payslip) ties the halves together: the entry in the
// later month says which entry it came from, and the entry here, once lowered, says where its rest went. An entry here
// that a later entry points to, and that does not point back, still holds the whole amount: it would be taken twice.

/** The server keeps up to 500 characters of a note. */
export const NOTE_MAX = 500;

/** "#" and the first 8 characters of the other entry's id: enough to tell it from the person's other entries. */
export const moveMark = (id: string) => `#${id.slice(0, 8).toLowerCase()}`;

/** The note with one more line; the old text is shortened when both would not fit. */
export function markedNote(note: string | null | undefined, line: string): string {
  const base = (note ?? '').trim();
  const room = NOTE_MAX - line.length - 1;
  const kept = base.length > room ? `${base.slice(0, Math.max(0, room - 1))}…` : base;
  return kept ? `${kept}\n${line}` : line;
}

function marksOf(note: string | null | undefined): Set<string> {
  return new Set(Array.from((note ?? '').matchAll(/#([0-9a-f]{8})(?![0-9a-f])/gi), (match) => `#${match[1]!.toLowerCase()}`));
}

/** The note of `entry` names `other`: for the later entry, where it came from; for the entry here, where its rest went. */
export const pointsTo = (entry: Pick<RunEntry, 'note'>, other: Pick<RunEntry, 'id'>) => marksOf(entry.note).has(moveMark(other.id));

/** How much an entry is: days for an entry in days, else halalas. */
export const wholeOf = (entry: Pick<RunEntry, 'amount' | 'days'>) => entry.days ?? entry.amount ?? 0;

export interface HalfMove {
  /** Here, still whole. */
  entry: RunEntry;
  /** In the later month, entered as its rest. */
  later: RunEntry;
  laterRun: PayrollRun;
}

/** Each entry here whose rest is in a later month while the entry was not lowered or deleted. */
export function halfMoves(here: readonly RunEntry[], later: readonly { run: PayrollRun; entries: readonly RunEntry[] }[]): HalfMove[] {
  const found: HalfMove[] = [];
  for (const { run, entries } of later) {
    for (const rest of entries) {
      const marks = marksOf(rest.note);
      if (marks.size === 0) continue;
      const entry = here.find((one) => one.employee_id === rest.employee_id && one.kind === rest.kind && marks.has(moveMark(one.id)));
      if (entry && !pointsTo(entry, rest)) found.push({ entry, later: rest, laterRun: run });
    }
  }
  return found;
}

/**
 * What finishing would leave here, from the entries as they are now: the rest is taken off the entry here; `stays`
 * null = nothing is left, the entry is deleted. Null when it cannot be finished: the entry here is now smaller than the
 * rest, or one is in days and the other in riyals. Then only taking the later entry back is offered.
 */
export function finishPlan(entry: Pick<RunEntry, 'amount' | 'days'>, later: Pick<RunEntry, 'amount' | 'days'>): { stays: number | null } | null {
  if (!entry.days !== !later.days) return null;
  const left = wholeOf(entry) - wholeOf(later);
  if (left < 0) return null;
  return { stays: left === 0 ? null : left };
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
