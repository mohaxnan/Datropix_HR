import { PencilIcon, Trash2Icon } from 'lucide-react';
import { useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogTitle } from '@/components/ui/dialog';
import { DeleteEntryDialog, EntryDialog } from './EntryDialog';
import { EntryFilesButton, EntryFilesDialog } from './EntryFiles';
import type { EntryKind, PayrollRun, RunEntry } from './payrollTypes';
import { CorrectedNote, EntryValue, useLineLabel } from './payrollUi';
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
      description={run.status === 'DRAFT' ? undefined : t('edit.hint')}
      submitLabel={() => t('edit.save')}
      onClose={onClose}
      onRefused={onRefused}
      onStale={onStale}
      onEdited={onEdited}
    />
  );
}

/**
 * The entries behind one cell of the run's table (q444-1): what was entered for this employee, with its
 * files, and the way to correct it. Opened from the cell, before and after the calculation.
 */
export function CellEntriesDialog({
  run,
  kind,
  employeeId,
  name,
  items,
  isNew,
  editable,
  onClose,
  onEdited,
  onDeleted,
  onFilesClosed,
  onRefused,
  onStale,
}: {
  run: PayrollRun;
  kind: EntryKind;
  employeeId: string;
  /** The employee. */
  name: string;
  /** All entries of the run. */
  items: readonly RunEntry[];
  /** Not in the numbers yet. */
  isNew: (entry: RunEntry) => boolean;
  editable: boolean;
  onClose: () => void;
  onEdited: (before: RunEntry, after: RunEntry) => void;
  onDeleted: (entry: RunEntry) => void;
  /** The number of files may be another one now. */
  onFilesClosed: () => void;
  /** The run closed meanwhile. */
  onRefused: () => void;
  onStale: () => void;
}) {
  const { t } = usePayrollTranslation();
  const lineLabel = useLineLabel();
  const [removing, setRemoving] = useState<RunEntry | null>(null);
  const [editing, setEditing] = useState<RunEntry | null>(null);
  const [filesOf, setFilesOf] = useState<RunEntry | null>(null);
  // The button that opened the list goes away with the last entry: then the row's "+" takes the focus.
  const [opener] = useState(() => document.activeElement);
  const row = useRef(opener?.closest('tr') ?? null);
  const entries = items.filter((item) => item.employee_id === employeeId && item.kind === kind);
  const canEdit = entries.some((entry) => entry.version !== undefined);

  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : onClose())}>
      <DialogContent
        closeLabel={t('cell.close')}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          const back = opener?.isConnected ? opener : row.current?.querySelector(`[data-add="${kind}"]`);
          if (back instanceof HTMLElement) back.focus();
        }}
      >
        <DialogTitle>{t(`cell.title.${kind}`, { name })}</DialogTitle>
        <DialogDescription>{t(editable && !canEdit && entries.length > 0 ? 'cell.fix' : 'cell.readOnly')}</DialogDescription>
        {kind === 'OVERTIME' ? <p className="text-sm">{t('cell.overtimeRate')}</p> : null}
        {entries.length === 0 ? <p className="text-sm">{t('cell.empty')}</p> : null}
        <ul className="divide-y divide-border">
          {entries.map((entry) => (
            <li key={entry.id} className="flex flex-col gap-2 py-3 text-sm">
              <div>
                <p className="font-semibold wrap-anywhere">{lineLabel(entry)}</p>
                <p className="tabular-nums">
                  <EntryValue entry={entry} />
                </p>
                {entry.note ? (
                  <p className="text-muted-foreground wrap-anywhere">
                    {t('col.note')}: {entry.note}
                  </p>
                ) : null}
                {isNew(entry) ? <p className="text-xs text-warning-fg">{t('row.uncalculated')}</p> : <CorrectedNote entry={entry} stale={run.needs_recalculation} />}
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
            onClose={() => setRemoving(null)}
            onRefused={onRefused}
            onDeleted={() => {
              setRemoving(null);
              onDeleted(removing);
              if (entries.every((entry) => entry.id === removing.id)) onClose();
            }}
          />
        ) : null}
      </DialogContent>
    </Dialog>
  );
}
