import { PaperclipIcon } from 'lucide-react';
import { useState } from 'react';
import { Attachments, type AttachmentsSummary } from '@/components/attachments';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { useLineLabel } from './payrollUi';
import type { RunEntry } from './payrollTypes';
import { usePayrollTranslation } from './usePayrollTranslation';

/** The code payroll registered for its entries: `payroll::entry_files::ENTRY_OWNER_TYPE`. */
export const ENTRY_OWNER_TYPE = 'payroll_run_entry';

/** Opens the files of a saved entry. Nothing to show: no file, and none can be added. */
export function EntryFilesButton({
  entry,
  editable,
  of,
  onOpen,
}: {
  entry: RunEntry;
  editable: boolean;
  /** Names the row for a screen reader. */
  of: string;
  onOpen: () => void;
}) {
  const { t } = usePayrollTranslation();
  if (entry.file_count === 0 && !editable) return null;
  return (
    <Button type="button" variant="ghost" size="sm" className="max-sm:h-11" onClick={onOpen}>
      <PaperclipIcon aria-hidden="true" />
      {entry.file_count > 0 ? t('files.count', { n: entry.file_count }) : t('files.add')} <span className="sr-only">{of}</span>
    </Button>
  );
}

/** The files of a saved entry; on a run that is no longer open they can only be opened. */
export function EntryFilesDialog({ entry, readOnly, onClose }: { entry: RunEntry; readOnly: boolean; onClose: () => void }) {
  const { t } = usePayrollTranslation();
  const lineLabel = useLineLabel();
  const [opener] = useState(() => document.activeElement);
  const [files, setFiles] = useState<AttachmentsSummary | null>(null);
  // Leaving now would stop the upload.
  const uploading = files !== null && files.pending > 0;
  return (
    <Dialog open onOpenChange={(open) => (!open && !uploading ? onClose() : undefined)}>
      <DialogContent
        closeLabel={t('common.close')}
        // Opened from state, not from a Radix trigger: the button that opened it gets the focus back here.
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
        }}
      >
        <DialogTitle>{t('files.title', { type: lineLabel(entry) })}</DialogTitle>
        <DialogDescription>
          {t('files.audience')} {t(readOnly ? 'files.readOnly' : 'files.hint')}
        </DialogDescription>
        <Attachments ownerType={ENTRY_OWNER_TYPE} ownerId={entry.id} readOnly={readOnly} onSummaryChange={setFiles} />
        <p role="status" className="text-sm text-muted-foreground empty:hidden">
          {uploading ? t('files.wait') : null}
        </p>
        <DialogFooter>
          <Button type="button" variant="outline" disabled={uploading} onClick={onClose}>
            {t('common.close')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
