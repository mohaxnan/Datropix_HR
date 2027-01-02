import type { SheetEmployee, SheetPayRunState, TimeSheet } from './sheetTypes';

/** Pure rules of confirming and reopening the monthly sheet (spec ux/15 §6.4, §6.5). */

/** The sheet a difference of an earlier month belongs to (T-0288); `group` null = the one of the legal entity. */
export interface WaitingSheet {
  readonly month: string;
  readonly group: string | null;
}

/** The refusal names it in a detail of its own: `sheet:<YYYY-MM>` or `sheet:<YYYY-MM>/<pay group>`. */
export function waitingSheetOf(details: readonly { field: string }[]): WaitingSheet | undefined {
  for (const { field } of details) {
    const match = /^sheet:(\d{4}-\d{2})(?:\/([0-9a-f-]{36}))?$/i.exec(field);
    if (match) return { month: match[1]!, group: match[2] ?? null };
  }
  return undefined;
}

/** The differences themselves, oldest first, each in a detail `difference:<id>`; the server names at most 50 (T-0293). */
export const waitingDifferencesOf = (details: readonly { field: string }[]): string[] =>
  details.flatMap(({ field }) => /^difference:([0-9a-f-]{36})$/i.exec(field)?.[1] ?? []);

/** Only undecided rows stand in the way, and people punched: the whole sheet may be left out of pay instead (T-0288). */
export const mayLeaveOut = (sheet: TimeSheet, blockers: readonly Blocker[]): boolean =>
  !sheet.no_punches && sheet.facts_key !== null && blockers.every(({ code }) => code === 'ITEMS' || code === 'MUST' || code === 'STOP');

/** Something that stops the confirmation. The codes are also the words: `confirm.block.<code>`. */
export type Blocker =
  /** `ITEMS`, `EARLIER`: the server stopped at something the sheet read afterwards does not show. */
  | { readonly code: 'NOT_OVER' | 'REACH' | 'ITEMS' }
  /** `sheet`: where the difference waits, when the server names it. */
  | { readonly code: 'EARLIER'; readonly sheet?: WaitingSheet; readonly ids?: readonly string[] }
  /** `ids`: those the server named when it refused. */
  | { readonly code: 'DIFFERENCES'; readonly count: number; readonly ids?: readonly string[] }
  | { readonly code: 'MUST' | 'STOP'; readonly count: number };

/** A month without any punch: the sheet offers only the confirmation with no effect on pay. */
export function isWithoutPunches(sheet: TimeSheet): boolean {
  return sheet.no_punches && sheet.computed_to !== null;
}

/**
 * Open rows that stop the confirmation, and the rest (a missing punch, for example) that may stay open (T-0231 s3).
 * With the company setting STOP every open row stops it.
 */
export function openRowsOf(sheet: Pick<TimeSheet, 'counts' | 'policy'>): { must: number; mayStay: number } {
  const { open_items, must_items } = sheet.counts;
  const must = sheet.policy.open_exceptions === 'STOP' ? open_items : Math.min(must_items, open_items);
  return { must, mayStay: open_items - must };
}

/**
 * What the server would refuse, known from the sheet itself; all of it at once, so nobody is sent back
 * step by step. The server checks again (`refusedBlockers`).
 */
export function confirmBlockers(sheet: TimeSheet, today: string): Blocker[] {
  if (sheet.status !== 'OPEN') return [];
  const blockers: Blocker[] = [];
  const { open_items, must_items } = sheet.counts;
  if (sheet.facts_key === null) blockers.push({ code: 'REACH' });
  if (today <= sheet.closes_on) blockers.push({ code: 'NOT_OVER' });
  if (sheet.differences.earlier > 0) blockers.push({ code: 'DIFFERENCES', count: sheet.differences.earlier });
  if (!isWithoutPunches(sheet)) {
    if (sheet.policy.open_exceptions === 'STOP' && open_items > 0) blockers.push({ code: 'STOP', count: open_items });
    else if (must_items > 0) blockers.push({ code: 'MUST', count: must_items });
  }
  return blockers;
}

/**
 * After a refused confirmation and a new read of the sheet: the reasons to show. A reason the sheet
 * itself does not show comes from the refusal, so the reader never sees another reason than the server's.
 */
export function refusedBlockers(sheet: TimeSheet, today: string, refusal: { field: string; code: string; sheet?: WaitingSheet; ids?: readonly string[] }): Blocker[] {
  const { ids } = refusal;
  const known = confirmBlockers(sheet, today).map((blocker): Blocker => (blocker.code === 'DIFFERENCES' && ids?.length ? { ...blocker, ids } : blocker));
  const missing = (code: Blocker['code']) => !known.some((blocker) => blocker.code === code);
  if (refusal.code === 'OUT_OF_REACH' && missing('REACH')) return [{ code: 'REACH' }, ...known];
  if (refusal.code === 'NOT_OVER' && missing('NOT_OVER')) return [{ code: 'NOT_OVER' }, ...known];
  if (refusal.code === 'ITEMS_OPEN' && refusal.field === 'items' && missing('MUST') && missing('STOP')) return [{ code: 'ITEMS' }, ...known];
  if (refusal.code === 'ITEMS_OPEN' && refusal.field === 'differences' && missing('DIFFERENCES')) return [{ code: 'EARLIER', sheet: refusal.sheet, ...(ids?.length ? { ids } : {}) }, ...known];
  return known;
}

/** The numbers a person reads before confirming, over everyone who is on the sheet and not left out. */
export interface SheetSummary {
  readonly people: number;
  readonly excluded: number;
  readonly absent_days: number;
  readonly absent_people: number;
  readonly excused_days: number;
  readonly leave_days: number;
  readonly late_minutes: number;
  readonly early_leave_minutes: number;
  readonly short_minutes: number;
  readonly missing_punch_days: number;
  /** Of these days nothing is deducted (T-0284): what was found on them is in the numbers above. */
  readonly deduction_exempt_days: number;
  readonly overtime_accepted_minutes: number;
  readonly overtime_people: number;
  readonly overtime_refused_minutes: number;
}

export function summaryOf(rows: readonly SheetEmployee[]): SheetSummary {
  const counted = rows.filter((row) => row.state !== 'EXCLUDED');
  const sum = (field: keyof SheetEmployee['totals']) => counted.reduce((total, row) => total + (row.totals[field] ?? 0), 0);
  const having = (field: keyof SheetEmployee['totals']) => counted.filter((row) => (row.totals[field] ?? 0) > 0).length;
  return {
    people: rows.length,
    excluded: rows.length - counted.length,
    absent_days: sum('absent_days'),
    absent_people: having('absent_days'),
    excused_days: sum('excused_days'),
    leave_days: sum('leave_days'),
    late_minutes: sum('late_minutes'),
    early_leave_minutes: sum('early_leave_minutes'),
    short_minutes: sum('short_minutes'),
    missing_punch_days: sum('missing_punch_days'),
    deduction_exempt_days: sum('deduction_exempt_days'),
    overtime_accepted_minutes: sum('overtime_accepted_minutes'),
    overtime_people: having('overtime_accepted_minutes'),
    overtime_refused_minutes: sum('overtime_refused_minutes'),
  };
}

/** The pay run was sent, approved or locked: the sheet stays closed. */
export function isPaySent(state: SheetPayRunState): state is 'SENT' | 'APPROVED' | 'LOCKED' {
  return state === 'SENT' || state === 'APPROVED' || state === 'LOCKED';
}

export const REOPEN_MIN = 10;

/** i18n key of the problem of a reopening reason, or null. */
export function reopenProblem(reason: string, max: number): string | null {
  const length = [...reason.trim()].length;
  return length < REOPEN_MIN || length > max ? 'reopen.reasonLength' : null;
}

/** The accepted minutes of a difference: a whole number from 0 to the waiting ones, or null. */
export function acceptedMinutes(text: string, waiting: number): number | null {
  if (!/^\d{1,5}$/.test(text)) return null;
  const value = Number(text);
  return value <= waiting ? value : null;
}
