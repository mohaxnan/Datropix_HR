import { useRef, useState } from 'react';
import { Dialog, DialogContent, DialogDescription, DialogTitle } from '@/components/ui/dialog';
import { EntryList, type EntryListProps } from './EntryList';
import type { EntryKind } from './payrollTypes';
import { usePayrollTranslation } from './usePayrollTranslation';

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
  editable,
  wholeFormula,
  onClose,
  ...list
}: Omit<EntryListProps, 'entries' | 'onEmptied' | 'kinds' | 'source'> & {
  kind: EntryKind;
  employeeId: string;
  /** The employee. */
  name: string;
  /** His overtime was worked out by a whole formula of the company. */
  wholeFormula: boolean;
  onClose: () => void;
}) {
  const { t } = usePayrollTranslation();
  // The button that opened the list goes away with the last entry: then the "+" of its cell takes the focus, else the first of the row.
  const [opener] = useState(() => document.activeElement);
  const cell = useRef(opener?.closest('td') ?? null);
  const row = useRef(opener?.closest('tr') ?? null);
  const entries = items.filter((item) => item.employee_id === employeeId && item.kind === kind);
  const canEdit = entries.some((entry) => entry.version !== undefined);

  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : onClose())}>
      <DialogContent
        closeLabel={t('cell.close')}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          const back = opener?.isConnected ? opener : (cell.current?.isConnected && cell.current.querySelector('[data-add]')) || row.current?.querySelector(`[data-add="${kind}"]`);
          if (back instanceof HTMLElement) back.focus();
        }}
      >
        <DialogTitle>{t(`cell.title.${kind}`, { name })}</DialogTitle>
        <DialogDescription>{t(editable && !canEdit && entries.length > 0 ? 'cell.fix' : 'cell.readOnly')}</DialogDescription>
        {kind === 'OVERTIME' && !wholeFormula ? <p className="text-sm">{t('cell.overtimeRate')}</p> : null}
        {entries.length === 0 ? <p className="text-sm">{t('cell.empty')}</p> : null}
        <EntryList {...list} name={name} run={run} items={items} entries={entries} editable={editable} onEmptied={onClose} source="TABLE_CELL" />
      </DialogContent>
    </Dialog>
  );
}
