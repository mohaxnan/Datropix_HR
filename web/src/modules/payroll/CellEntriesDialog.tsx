import { Trash2Icon } from 'lucide-react';
import { useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogTitle } from '@/components/ui/dialog';
import { DeleteEntryDialog } from './EntryDialog';
import { formatHours } from './payrollModel';
import type { EntryKind, RunEntry } from './payrollTypes';
import { Sar, useLineLabel } from './payrollUi';
import { isUncalculated } from './runEntries';
import { usePayrollTranslation } from './usePayrollTranslation';

/**
 * The entries behind one cell of the run's table (q444-1): what was entered for this employee, and the
 * way back when it was wrong. Opened from the cell, before and after the calculation.
 */
export function CellEntriesDialog({
  kind,
  name,
  month,
  entries,
  calculatedAt,
  editable,
  onClose,
  onDeleted,
  onRefused,
}: {
  kind: EntryKind;
  /** The employee. */
  name: string;
  /** `YYYY-MM` of the run. */
  month: string;
  /** Of this employee and this kind. */
  entries: readonly RunEntry[];
  calculatedAt: string | null;
  editable: boolean;
  onClose: () => void;
  onDeleted: (entry: RunEntry) => void;
  /** The run closed meanwhile. */
  onRefused: () => void;
}) {
  const { t } = usePayrollTranslation();
  const lineLabel = useLineLabel();
  const [removing, setRemoving] = useState<RunEntry | null>(null);
  // The button that opened the list goes away with the last entry: then the row's "+" takes the focus.
  const [opener] = useState(() => document.activeElement);
  const row = useRef(opener?.closest('tr') ?? null);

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
        <DialogDescription>{t(editable ? 'cell.fix' : 'cell.readOnly')}</DialogDescription>
        {kind === 'OVERTIME' ? <p className="text-sm">{t('cell.overtimeRate')}</p> : null}
        {entries.length === 0 ? <p className="text-sm">{t('cell.empty')}</p> : null}
        <ul className="divide-y divide-border">
          {entries.map((entry) => (
            <li key={entry.id} className="flex items-start justify-between gap-3 py-3 text-sm">
              <div className="min-w-0 flex-1">
                <p className="font-semibold wrap-anywhere">{lineLabel(entry)}</p>
                <p className="tabular-nums">
                  {entry.kind === 'OVERTIME' ? (
                    t('entries.hours', { h: formatHours(entry.overtime_minutes ?? 0) })
                  ) : (
                    <Sar halalas={entry.amount ?? 0} unit />
                  )}
                </p>
                {entry.note ? (
                  <p className="text-muted-foreground wrap-anywhere">
                    {t('col.note')}: {entry.note}
                  </p>
                ) : null}
                {isUncalculated(entry, calculatedAt) ? <p className="text-xs text-warning-fg">{t('row.uncalculated')}</p> : null}
              </div>
              {editable ? (
                <Button type="button" variant="outline" size="sm" className="max-md:h-11" onClick={() => setRemoving(entry)}>
                  <Trash2Icon aria-hidden="true" />
                  {t('entries.remove')} <span className="sr-only">{lineLabel(entry)}</span>
                </Button>
              ) : null}
            </li>
          ))}
        </ul>
        {removing ? (
          <DeleteEntryDialog
            entry={removing}
            month={month}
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
