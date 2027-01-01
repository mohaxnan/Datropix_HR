import type { EntryKind, EntryValuesThen, PayrollEntryEvent, PayrollEntryHistory } from '../payrollTypes';

// What happened to the entries behind one item of one person (T-0278 S3): plain rules, no screen.

/** One change, as the drawer tells it. */
export interface TrailLine {
  key: string;
  at: string;
  who: PayrollEntryEvent['by'];
  /** Not done by a person of the company. */
  bySystem: boolean;
  /** What changed most: the value, else the name, else the payment way, else the consent, else only the note. */
  what: 'added' | 'deleted' | 'value' | 'name' | 'way' | 'consent' | 'note';
  kind: EntryKind;
  before: EntryValuesThen | null;
  after: EntryValuesThen | null;
  reason: string | null;
  /** Its place in the history of the entry: two changes may have the same moment. */
  index: number;
}

const sameValue = (a: EntryValuesThen, b: EntryValuesThen) => a.amount === b.amount && a.overtime_minutes === b.overtime_minutes && a.days === b.days;

/** Paid another way than before (T-0280 S3f). */
export const isMoved = (a: EntryValuesThen, b: EntryValuesThen) => (a.payment_way ?? 'IN_RUN') !== (b.payment_way ?? 'IN_RUN');

function whatOf({ action, before, after }: PayrollEntryEvent): TrailLine['what'] {
  if (action === 'ADDED' || !before) return 'added';
  if (action === 'DELETED' || !after) return 'deleted';
  if (!sameValue(before, after)) return 'value';
  if (before.code !== after.code) return 'name';
  if (isMoved(before, after)) return 'way';
  return before.consent_on === after.consent_on ? 'note' : 'consent';
}

/**
 * The changes of every entry that has, or once had, this item, the newest first: also of an entry that was deleted, or
 * that has another name now. `now` = the entries behind the item today: joining two names of the company leaves no event, so
 * the history of such an entry knows only its old name.
 */
export function trailOf(history: PayrollEntryHistory, code: string, kind: 'EARNING' | 'DEDUCTION', now: readonly string[] = []): TrailLine[] {
  return history.entries
    .filter((entry) => (entry.kind === 'DEDUCTION' ? 'DEDUCTION' : 'EARNING') === kind)
    .filter((entry) => now.includes(entry.entry_id) || entry.events.some(({ before, after }) => before?.code === code || after?.code === code))
    .flatMap((entry) =>
      entry.events.map((event, index) => ({
        key: `${entry.entry_id}-${index}`,
        at: event.at,
        who: event.by,
        bySystem: event.actor_kind !== 'USER',
        what: whatOf(event),
        kind: entry.kind,
        before: event.before,
        after: event.after,
        reason: event.reason,
        index,
      })),
    )
    .sort((a, b) => b.at.localeCompare(a.at) || b.index - a.index);
}
