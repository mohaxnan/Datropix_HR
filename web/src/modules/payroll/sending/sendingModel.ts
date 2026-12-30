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

/**
 * The same item with what does not stay, for the later month. Its consent date stays behind: that was for the whole
 * amount. The note goes with it without the old link lines (q552-1): they were about other steps. `fromText` given =
 * one line is added that links the new entry to this one, and only to this one.
 */
export function restOf(entry: RunEntry, stays: number, fromText: string | null = null): RunEntryInput {
  const { employee_id, kind, code, days, amount } = entry;
  const kept = withoutLinks(entry.note);
  const note = fromText === null ? kept || null : markedNote(kept, `${fromText} ${fromMark(entry.id)}`);
  return days ? { employee_id, kind, days: days - stays, note } : { employee_id, kind, code, amount: (amount ?? 0) - stays, note };
}

// --- a split or move that stopped half-way (q546-1, q546-2) ------------------------------------------
//
// The two steps are two calls. The note (for HR only, never on a payslip) ties the halves together: the entry in the
// later month says which entry it came from ("#from-…"), and the entry here, once lowered, says where its rest went
// ("#to-…"). An entry here that a later entry came from, and that does not name it back, still holds the whole amount:
// it would be taken twice. Each step is read from its own two links only (q552-1): a rest that is split or moved
// again gets a new entry whose only "from" is the rest, so the first month is never shown half-way for it.

/** The server keeps up to 500 characters of a note. */
export const NOTE_MAX = 500;

/** The first 8 characters of an entry's id: enough to tell it from the person's other entries. */
const shortId = (id: string) => id.slice(0, 8).toLowerCase();
/** In the later entry: the entry it came from. */
export const fromMark = (id: string) => `#from-${shortId(id)}`;
/** In the entry here, once lowered: the entry its rest went to. */
export const toMark = (id: string) => `#to-${shortId(id)}`;
const LINK = /#(from|to)-([0-9a-f]{8})(?![0-9a-f])/gi;
const hasLink = (line: string) => new RegExp(LINK.source, 'i').test(line);

/** The note without the lines that link it to other entries. */
export function withoutLinks(note: string | null | undefined): string {
  return (note ?? '').split('\n').filter((line) => !hasLink(line)).join('\n').trim();
}

/**
 * The note with one more line. When all would not fit, the free text is shortened; the link lines already there are
 * kept whole, since they say where the money is.
 */
export function markedNote(note: string | null | undefined, line: string): string {
  const lines = (note ?? '').trim().split('\n');
  const links = lines.filter(hasLink);
  const text = lines.filter((one) => !hasLink(one)).join('\n').trim();
  const tail = [...links, line].join('\n');
  const room = NOTE_MAX - tail.length - 1;
  const kept = text.length > room ? (room > 1 ? `${text.slice(0, room - 1)}…` : '') : text;
  return kept ? `${kept}\n${tail}` : tail;
}

/** The note of an entry here, lowered: one line naming where its rest went. */
export const loweredNote = (entry: Pick<RunEntry, 'note'>, toText: string, later: Pick<RunEntry, 'id'>) =>
  markedNote(entry.note, `${toText} ${toMark(later.id)}`);

function linksOf(note: string | null | undefined, kind: 'from' | 'to'): string[] {
  return Array.from((note ?? '').matchAll(LINK), (match) => ({ kind: match[1]!.toLowerCase(), id: match[2]!.toLowerCase() }))
    .filter((link) => link.kind === kind)
    .map((link) => link.id);
}

/** The entry this one came from; when a note somehow names more than one, the last one written. */
export const cameFrom = (entry: Pick<RunEntry, 'note'>): string | null => linksOf(entry.note, 'from').at(-1) ?? null;

/** The entry here names `later` as where its rest went. */
export const pointsTo = (entry: Pick<RunEntry, 'note'>, later: Pick<RunEntry, 'id'>) => linksOf(entry.note, 'to').includes(shortId(later.id));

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
      const from = cameFrom(rest);
      if (!from) continue;
      const entry = here.find((one) => one.employee_id === rest.employee_id && one.kind === rest.kind && shortId(one.id) === from);
      if (entry && !pointsTo(entry, rest)) found.push({ entry, later: rest, laterRun: run });
    }
  }
  return found;
}

/**
 * When `entry` is the rest of a split or move whose entry in the earlier month still holds the whole amount: that
 * entry and its run. Such a rest is never split or moved again (q552-1): its new entry would name only the rest, and
 * the earlier month would no longer be found half-way. `earlier` = runs before this one; an entry not among them was
 * deleted, i.e. the step was finished.
 */
export function unfinishedSource(entry: RunEntry, earlier: readonly { run: PayrollRun; entries: readonly RunEntry[] }[]): { source: RunEntry; run: PayrollRun } | null {
  const from = cameFrom(entry);
  if (!from) return null;
  for (const { run, entries } of earlier) {
    const source = entries.find((one) => one.employee_id === entry.employee_id && one.kind === entry.kind && shortId(one.id) === from);
    if (source) return pointsTo(source, entry) ? null : { source, run };
  }
  return null;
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
export function laterMonths(run: Pick<PayrollRun, 'legal_entity_id' | 'month' | 'pay_group_id'>, runs: readonly PayrollRun[]): { /** Those of the group of this run first. */ open: PayrollRun[]; /** The group of this run has an open one. */ own: boolean; /** Its first month without a run. */ next: string } {
  const ofGroup = (one: PayrollRun) => one.pay_group_id === run.pay_group_id;
  const all = runs.filter((one) => one.legal_entity_id === run.legal_entity_id && one.month > run.month).sort((a, b) => Number(ofGroup(b)) - Number(ofGroup(a)) || a.month.localeCompare(b.month));
  const later = all.filter(ofGroup);
  let next = shiftMonth(run.month, 1);
  while (later.some((one) => one.month === next)) next = shiftMonth(next, 1);
  // A trial run takes no entry (T-0244 S9): never a target, but it holds its month for `next`.
  const open = all.filter((one) => isOpenRun(one) && one.is_trial !== true);
  return { open, own: open.some(ofGroup), next };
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
