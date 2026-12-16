import type { EntryKind, RunEntry } from './payrollTypes';

/** An entry deleted on this screen, and the calculation the table showed then. */
export interface DeletedEntry {
  entry: RunEntry;
  calculatedAt: string | null;
}

/** What was added and what was deleted after the calculation: halalas, or minutes for OVERTIME. */
export interface Uncalculated {
  added: number;
  removed: number;
}

/** Saved after the last calculation (or the run was never calculated): not in the net yet. */
export function isUncalculated(entry: Pick<RunEntry, 'created_at'>, calculatedAt: string | null): boolean {
  return !calculatedAt || Date.parse(entry.created_at) > Date.parse(calculatedAt);
}

/**
 * The changes since the calculation made at `calculatedAt`. The server only says THAT the entries
 * changed, so a deletion is known only on the screen it was made on; an entry that never entered a
 * calculation leaves no trace when it is deleted.
 */
export function uncalculatedChanges(entries: readonly RunEntry[], deleted: readonly DeletedEntry[], calculatedAt: string | null) {
  const added = entries.filter((entry) => isUncalculated(entry, calculatedAt));
  const removed = deleted.flatMap((item) =>
    item.calculatedAt === calculatedAt && !isUncalculated(item.entry, calculatedAt) ? [item.entry] : [],
  );
  const inside = new Map<string, number>();
  for (const entry of entries) {
    if (isUncalculated(entry, calculatedAt)) continue;
    const key = cellKey(entry.employee_id, entry.kind);
    inside.set(key, (inside.get(key) ?? 0) + valueOf(entry));
  }
  const cells = new Map<string, Uncalculated>();
  const cell = (entry: RunEntry) => {
    const key = cellKey(entry.employee_id, entry.kind);
    const found = cells.get(key) ?? { added: 0, removed: 0 };
    cells.set(key, found);
    return found;
  };
  for (const entry of added) cell(entry).added += valueOf(entry);
  for (const entry of removed) cell(entry).removed += valueOf(entry);
  return {
    added: added.length,
    removed: removed.length,
    of: (employeeId: string, kind: EntryKind) => cells.get(cellKey(employeeId, kind)) ?? null,
    /** What was entered for this cell and is already in the calculation. */
    calculated: (employeeId: string, kind: EntryKind) => inside.get(cellKey(employeeId, kind)) ?? 0,
  };
}

export type UncalculatedChanges = ReturnType<typeof uncalculatedChanges>;

const cellKey = (employeeId: string, kind: EntryKind) => `${employeeId}:${kind}`;
const valueOf = (entry: RunEntry) => (entry.kind === 'OVERTIME' ? entry.overtime_minutes : entry.amount) ?? 0;
