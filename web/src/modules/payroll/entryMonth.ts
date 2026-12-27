import { shiftMonth } from '@/modules/leave/leaveModel';
import { nameKey } from './entryName';
import type { EntryKind, PayrollRun, RunEntry, RunEntryInput, RunStatus } from './payrollTypes';

/** Only a DRAFT or CALCULATED run takes a new entry (the server refuses the rest with RUN_NOT_OPEN). */
export function isOpenRun(run: { status: RunStatus }): boolean {
  return run.status === 'DRAFT' || run.status === 'CALCULATED';
}

/**
 * Which month an entry from the employee's file enters (spec 14 §2.2, cases M1–M6):
 * - `open`: one open run (M1, nothing to ask) or several (M2, `preselected` is only a proposal). A trial run (T-0244 S9)
 *   is offered but never proposed: what enters it is never paid and is deleted with it; only trial runs = no proposal.
 * - `create`: no open run. `month` is the only run that can be created; `newest` is the run that
 *   explains why (null when this month simply has no run yet, M3).
 */
export type EntryMonthPlan =
  | { kind: 'open'; runs: PayrollRun[]; preselected: PayrollRun | null }
  | { kind: 'create'; month: string; newest: PayrollRun | null };

/** `runs` = the runs of ONE legal entity (one per month), in any order; `thisMonth` = `YYYY-MM`. */
export function planEntryMonth(runs: readonly PayrollRun[], thisMonth: string): EntryMonthPlan {
  const byMonth = [...runs].sort((a, b) => a.month.localeCompare(b.month));
  const open = byMonth.filter(isOpenRun);
  const oldestOpen = open[0];
  if (oldestOpen) {
    const live = open.filter((run) => run.is_trial !== true);
    return { kind: 'open', runs: open, preselected: live.find((run) => run.month === thisMonth) ?? live[0] ?? null };
  }
  const newest = byMonth.at(-1);
  if (!newest || !byMonth.some((run) => run.month === thisMonth)) return { kind: 'create', month: thisMonth, newest: null };
  return { kind: 'create', month: shiftMonth(newest.month, 1), newest };
}

/**
 * The same employee's entry with this item (kind, name and amount / hours), if the run has one. A
 * typed name is compared without spelling differences, as the server does.
 */
export function findSameEntry(
  entries: readonly RunEntry[],
  body: RunEntryInput,
  labelOf: (entry: RunEntry) => string,
): RunEntry | null {
  const sameName = (entry: RunEntry) =>
    body.code ? entry.code === body.code : nameKey(entry.name_ar ?? labelOf(entry)) === nameKey(body.name_ar ?? '');
  return (
    entries.find(
      (entry) =>
        entry.employee_id === body.employee_id &&
        entry.kind === body.kind &&
        (body.kind === 'OVERTIME'
          ? entry.overtime_minutes === body.overtime_minutes
          : body.days
            ? entry.days === body.days
            : !entry.days && entry.amount === body.amount && sameName(entry)),
    ) ?? null
  );
}

/**
 * A key for one new entry (UUID v4). `crypto.randomUUID` is missing on a page that is not served over
 * https, so the random bytes are formatted here.
 */
export function newEntryKey(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6]! & 0x0f) | 0x40;
  bytes[8] = (bytes[8]! & 0x3f) | 0x80;
  const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');
  return [hex.slice(0, 8), hex.slice(8, 12), hex.slice(12, 16), hex.slice(16, 20), hex.slice(20)].join('-');
}

/** Why the server refused an entry for this month: the run closed (M7) or does not pay him (M8). */
export type EntryRefusal = 'closed' | 'notInRun';

export function entryRefusalOf(details: ReadonlyArray<{ field: string; code: string }>): EntryRefusal | null {
  if (details.some((detail) => detail.code === 'RUN_NOT_OPEN')) return 'closed';
  if (details.some((detail) => detail.code === 'NOT_IN_RUN')) return 'notInRun';
  return null;
}

/** The dialog title per item kind (it follows the kind when the user changes it). */
export const ADD_TITLE: Record<EntryKind, string> = {
  DEDUCTION: 'add.deduction',
  ADDITION: 'add.addition',
  OVERTIME: 'add.overtime',
};
