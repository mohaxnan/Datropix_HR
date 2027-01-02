import type { EntryKind, EntryPaymentWay, RunEntry } from './payrollTypes';

/** An entry deleted or edited on this screen, as the calculation the table showed then had it. */
export interface ChangedEntry {
  entry: RunEntry;
  calculatedAt: string | null;
  /** Still in the run, with another content. Absent: deleted. */
  edited?: boolean;
}

/** A sum of entries: halalas (minutes for OVERTIME), and work days apart from them. */
export interface Entered {
  value: number;
  days: number;
}

/** Entries of a cell whose value was edited after the calculation. */
export interface Correction {
  before: Entered;
  after: Entered;
}

/** What was added and what was taken out of a cell after the calculation. An edit is a `Correction`. */
export interface Uncalculated {
  added: Entered;
  removed: Entered;
}

const NOTHING: Entered = { value: 0, days: 0 };
const wayOf = (entry: RunEntry): EntryPaymentWay => entry.payment_way ?? 'IN_RUN';
/** What is paid the other way is no part of the sum: an entry that moved between the ways leaves one and comes into the other. */
const plus = (sum: Entered, entry: RunEntry, way: EntryPaymentWay): Entered =>
  wayOf(entry) !== way
    ? sum
    : {
        value: sum.value + ((entry.kind === 'OVERTIME' ? entry.overtime_minutes : entry.amount) ?? 0),
        days: sum.days + (entry.days ?? 0),
      };
const cellKey = (employeeId: string, kind: EntryKind) => `${employeeId}:${kind}`;

/** Saved after the last calculation (or the run was never calculated): not in the net yet. */
export function isUncalculated(entry: Pick<RunEntry, 'created_at'>, calculatedAt: string | null): boolean {
  return !calculatedAt || Date.parse(entry.created_at) > Date.parse(calculatedAt);
}

/** Changed after it was entered, perhaps only its note: says nothing about the last calculation. */
export const isCorrected = (entry: Pick<RunEntry, 'version'>): boolean => (entry.version ?? 1) > 1;

function sameValue(a: RunEntry, b: RunEntry): boolean {
  return wayOf(a) === wayOf(b) && a.amount === b.amount && a.overtime_minutes === b.overtime_minutes && (a.days ?? null) === (b.days ?? null);
}

/** A note alone changes no pay: the server does not ask for a recalculation either. */
function samePay(a: RunEntry, b: RunEntry): boolean {
  return sameValue(a, b) && a.code === b.code && (a.name_ar ?? null) === (b.name_ar ?? null) && (a.name_en ?? null) === (b.name_en ?? null);
}

const isFor = (entry: RunEntry, calculatedAt: string | null) => (item: ChangedEntry) =>
  item.entry.id === entry.id && item.calculatedAt === calculatedAt;

/** Remembers an edit. After several edits it is still the first content that the calculation had. */
export function withEdited(changed: readonly ChangedEntry[], before: RunEntry, after: RunEntry, calculatedAt: string | null): ChangedEntry[] {
  if (isUncalculated(before, calculatedAt) || samePay(before, after) || changed.some(isFor(before, calculatedAt))) return [...changed];
  return [...changed, { entry: before, calculatedAt, edited: true }];
}

/** Remembers a deletion, also of an entry that was edited before. */
export function withDeleted(changed: readonly ChangedEntry[], entry: RunEntry, calculatedAt: string | null): ChangedEntry[] {
  const known = changed.find(isFor(entry, calculatedAt));
  return [...changed.filter((item) => item !== known), { entry: known?.entry ?? entry, calculatedAt }];
}

/**
 * The changes since the calculation made at `calculatedAt`. The server only says THAT the entries
 * changed, so a deletion or an edit is known only on the screen it was made on; an entry that never
 * entered a calculation leaves no trace when it is deleted. `stale` = the server says so: then the
 * entries that were ever corrected are named, because one of them may be the change.
 *
 * The sums of the cells are of one `way`: what the run pays, or what is paid by hand outside it (T-0280 S3f).
 */
export function uncalculatedChanges(entries: readonly RunEntry[], changed: readonly ChangedEntry[], calculatedAt: string | null, stale = false, way: EntryPaymentWay = 'IN_RUN') {
  const live = changed.filter((item) => item.calculatedAt === calculatedAt && !isUncalculated(item.entry, calculatedAt));
  const before = new Map(live.filter((item) => item.edited).map((item) => [item.entry.id, item.entry]));
  const inside = new Map<string, Entered>();
  const cells = new Map<string, Uncalculated>();
  const corrections = new Map<string, Correction>();
  const corrected = new Set<string>();
  const cell = (entry: RunEntry, side: keyof Uncalculated) => {
    const key = cellKey(entry.employee_id, entry.kind);
    const found = cells.get(key) ?? { added: NOTHING, removed: NOTHING };
    cells.set(key, { ...found, [side]: plus(found[side], entry, way) });
  };
  for (const entry of entries) {
    const old = before.get(entry.id);
    if (isUncalculated(entry, calculatedAt)) cell(entry, 'added');
    else if (old && !sameValue(old, entry)) {
      const key = cellKey(entry.employee_id, entry.kind);
      const found = corrections.get(key) ?? { before: NOTHING, after: NOTHING };
      corrections.set(key, { before: plus(found.before, old, way), after: plus(found.after, entry, way) });
    } else {
      const key = cellKey(entry.employee_id, entry.kind);
      inside.set(key, plus(inside.get(key) ?? NOTHING, entry, way));
      if (stale && isCorrected(entry) && wayOf(entry) === way) corrected.add(key);
    }
  }
  const deleted = live.filter((item) => !item.edited);
  for (const { entry } of deleted) cell(entry, 'removed');
  return {
    added: entries.filter((entry) => isUncalculated(entry, calculatedAt)).length,
    edited: before.size,
    removed: deleted.length,
    /** Deleted after the calculation, which still has them. */
    gone: deleted.map(({ entry }) => entry),
    of: (employeeId: string, kind: EntryKind) => cells.get(cellKey(employeeId, kind)) ?? null,
    /** Edited entries of this cell: what the calculation had, and what the next one will have. */
    correction: (employeeId: string, kind: EntryKind) => corrections.get(cellKey(employeeId, kind)) ?? null,
    /** What was entered for this cell and is already in the calculation. */
    calculated: (employeeId: string, kind: EntryKind) => inside.get(cellKey(employeeId, kind)) ?? NOTHING,
    /** Something in `calculated` was corrected at some time and the run has changes: look there. */
    corrected: (employeeId: string, kind: EntryKind) => corrected.has(cellKey(employeeId, kind)),
    /** This entry, as it is now, is not in the numbers yet. */
    isNew: (entry: RunEntry) => isUncalculated(entry, calculatedAt) || before.has(entry.id),
  };
}

export type UncalculatedChanges = ReturnType<typeof uncalculatedChanges>;
