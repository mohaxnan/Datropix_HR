import { PencilIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { DeleteEntryDialog, EntryDialog } from './EntryDialog';
import { EntryFilesButton, EntryFilesDialog } from './EntryFiles';
import { LegalHint, TripTwiceHint } from './LegalHints';
import { useDateFormatters } from '@/lib/date';
import { PRIOR_OVERPAYMENT } from './payrollModel';
import type { EntrySource, PayrollRun, RunEntry } from './payrollTypes';
import { CorrectedNote, EntryValue, useLineLabel } from './payrollUi';
import { OutsideMark } from './OutsideRun';
import { usePayrollTranslation } from './usePayrollTranslation';

/** The button that opens the edit of one entry. A server before #450 sends no `version`: nothing to press. */
export function EditEntryButton({ entry, of, onEdit, variant = 'outline' }: { entry: RunEntry; of: string; onEdit: () => void; variant?: 'outline' | 'ghost' }) {
  const { t } = usePayrollTranslation();
  if (entry.version === undefined) return null;
  return (
    <Button type="button" variant={variant} size="sm" className="max-md:h-11" onClick={onEdit}>
      <PencilIcon aria-hidden="true" />
      {t('edit.open')} <span className="sr-only">{of}</span>
    </Button>
  );
}

/** Changes one entry. `entry` follows the list behind it, so after "changed meanwhile" it is the new one. */
export function EditEntryDialog({
  run,
  entry,
  entries,
  onClose,
  onEdited,
  onRefused,
  onStale,
  source,
  name,
}: {
  run: PayrollRun;
  entry: RunEntry;
  /** The entries of the run, for the "same item twice" warning. */
  entries: readonly RunEntry[];
  onClose: () => void;
  onEdited: (before: RunEntry, after: RunEntry) => void;
  onRefused: () => void;
  /** Somebody else changed or deleted it: the list behind is read again. */
  onStale: () => void;
  source?: EntrySource;
  /** Whose entry it is. */
  name?: string;
}) {
  const { t } = usePayrollTranslation();
  const lineLabel = useLineLabel();
  return (
    <EntryDialog
      run={run}
      employeeId={entry.employee_id}
      existing={entries.filter((item) => item.id !== entry.id)}
      initialKind={entry.kind}
      fixedKind
      editing={entry}
      title={() => t('edit.title', { type: lineLabel(entry) })}
      description={(pays) => (run.status === 'DRAFT' || pays === 'OUTSIDE' ? undefined : t('edit.hint'))}
      submitLabel={() => t('edit.save')}
      source={source}
      name={name}
      onClose={onClose}
      onRefused={onRefused}
      onStale={onStale}
      onEdited={onEdited}
    />
  );
}

export interface EntryListProps {
  run: PayrollRun;
  /** All entries of the run. */
  items: readonly RunEntry[];
  /** The ones to show. */
  entries: readonly RunEntry[];
  /** Not in the numbers yet. */
  isNew: (entry: RunEntry) => boolean;
  editable: boolean;
  /** Say beside the name whether it is added or deducted: several kinds in one list. */
  kinds?: boolean;
  onEdited: (before: RunEntry, after: RunEntry) => void;
  onDeleted: (entry: RunEntry) => void;
  /** The last one shown was deleted: the focus has no button to go back to. */
  onEmptied: () => void;
  /** The number of files may be another one now. */
  onFilesClosed: () => void;
  /** The run closed meanwhile. */
  onRefused: () => void;
  onStale: () => void;
  /** Where the list is shown, for the audit row of a change (T-0244 S3). */
  source?: EntrySource;
  /** Whose entries they are. */
  name?: string;
}

/** Entries of one employee with their note and files, and the way to correct or delete each. */
export function EntryList({ run, items, entries, isNew, editable, kinds = false, onEdited, onDeleted, onEmptied, onFilesClosed, onRefused, onStale, source, name }: EntryListProps) {
  const { t } = usePayrollTranslation();
  const lineLabel = useLineLabel();
  const dates = useDateFormatters();
  const [removing, setRemoving] = useState<RunEntry | null>(null);
  const [editing, setEditing] = useState<RunEntry | null>(null);
  const [filesOf, setFilesOf] = useState<RunEntry | null>(null);
  return (
    <>
      <ul className="divide-y divide-border">
        {entries.map((entry) => (
          <li key={entry.id} className="flex flex-col gap-2 py-3 text-sm">
            <div>
              <p className="font-semibold wrap-anywhere">
                {lineLabel(entry)} {kinds && entry.kind !== 'OVERTIME' ? <span className="font-normal text-muted-foreground">({t(`kind.${entry.kind}`)})</span> : null} <OutsideMark entry={entry} />
              </p>
              <p className="tabular-nums">
                <EntryValue entry={entry} />
              </p>
              {entry.note ? (
                <p className="text-muted-foreground wrap-anywhere">
                  {t('col.note')}: {entry.note}
                </p>
              ) : null}
              {entry.code === PRIOR_OVERPAYMENT && entry.kind === 'DEDUCTION' ? (
                <p className={entry.consent_on ? 'text-muted-foreground' : 'text-warning-fg'}>
                  {entry.consent_on ? t('consent.given', { date: dates.civil(entry.consent_on) }) : t('consent.none')}
                </p>
              ) : null}
              {isNew(entry) ? <p className="text-xs text-warning-fg">{t('row.uncalculated')}</p> : <CorrectedNote entry={entry} stale={run.needs_recalculation} />}
              <LegalHint entry={entry} />
              <TripTwiceHint entry={entry} />
            </div>
            <div className="flex flex-wrap gap-2 empty:hidden">
              {editable ? <EditEntryButton entry={entry} of={lineLabel(entry)} onEdit={() => setEditing(entry)} /> : null}
              {editable ? (
                <Button type="button" variant="outline" size="sm" className="max-md:h-11" onClick={() => setRemoving(entry)}>
                  <Trash2Icon aria-hidden="true" />
                  {t('entries.remove')} <span className="sr-only">{lineLabel(entry)}</span>
                </Button>
              ) : null}
              <EntryFilesButton entry={entry} editable={editable} of={lineLabel(entry)} onOpen={() => setFilesOf(entry)} />
            </div>
          </li>
        ))}
      </ul>
      {editing ? (
        <EditEntryDialog
          run={run}
          entry={items.find((item) => item.id === editing.id) ?? editing}
          entries={items}
          source={source}
          name={name}
          onClose={() => setEditing(null)}
          onRefused={onRefused}
          onStale={onStale}
          onEdited={(before, after) => {
            setEditing(null);
            onEdited(before, after);
          }}
        />
      ) : null}
      {filesOf ? (
        <EntryFilesDialog
          entry={filesOf}
          readOnly={!editable}
          onClose={() => {
            setFilesOf(null);
            onFilesClosed();
          }}
        />
      ) : null}
      {removing ? (
        <DeleteEntryDialog
          entry={removing}
          month={run.month}
          source={source}
          name={name}
          onClose={() => setRemoving(null)}
          onRefused={onRefused}
          onDeleted={() => {
            setRemoving(null);
            onDeleted(removing);
            if (entries.every((entry) => entry.id === removing.id)) onEmptied();
          }}
        />
      ) : null}
    </>
  );
}
