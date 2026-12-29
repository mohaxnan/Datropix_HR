import type { useApiLoad } from '@/lib/apiResult';
import type { EntryKind, PayrollRun, RunEntry, RunEntryList } from '../payrollTypes';
import type { DrawerPerson } from './AmountDrawer';

/** The run with its one-off entries, as the table and the full list of entries share them. */
export interface RunMonth {
  run: PayrollRun;
  entries: ReturnType<typeof useApiLoad<RunEntryList>>;
  items: RunEntry[];
  editable: boolean;
  /** Entries changed after the calculation. */
  changed: boolean;
  onSaved: (entry: RunEntry, now: PayrollRun) => void;
  onSavedMany: (entries: RunEntry[]) => void;
  onDeleted: (entry: RunEntry) => void;
  onEdited: (before: RunEntry, after: RunEntry) => void;
  /** Somebody else changed an entry: the list is read again. */
  onEntryStale: () => void;
  /** This entry is not in the numbers yet. */
  isNew: (entry: RunEntry) => boolean;
  /** The files of an entry may have changed: their number is read again. */
  onFilesClosed: () => void;
  /** The run is no longer open: the page reads its status again. */
  onStale: () => void;
  /** Stops the salary of somebody, or pays it again (T-0278 S3); null = the run is closed, or not for this reader. */
  onSalary: ((person: { id: string; name: string }, held: boolean) => void) | null;
  /** Changes the salary of somebody from a date on (T-0278 S6); null = the run is closed, or not for this reader. */
  onEditSalary: ((person: DrawerPerson) => void) | null;
  /** Whose salary was changed on this page after the calculation. */
  newSalaries: ReadonlySet<string>;
  /** The loans of the people can still change this run (T-0279 S2): it is open and no trial. The right to change them is the loans module's own. */
  loansOpen: boolean;
  /** A loan was changed (its message), or the server refused a change (null): the run is read again, for its status and the recalculation. */
  onLoanChanged: (message: string | null) => void;
}

/** What the panel needs of the run and its entries. */
export const panelMonth = ({ run, items, isNew, editable, onEdited, onDeleted, onFilesClosed, onStale, onEntryStale }: RunMonth) => ({
  run, items, isNew, editable, onEdited, onDeleted, onFilesClosed, onRefused: onStale, onStale: onEntryStale,
});

export type ShowFor = (employeeId: string, name: string) => (kind: EntryKind) => void;
/** `item` = the column whose "+" was pressed: only its amount is asked then. */
export type AddEntry = (kind: EntryKind, item?: { code: string; label: string }) => void;
export type AddFor = ((employeeId: string, name: string) => AddEntry) | null;
