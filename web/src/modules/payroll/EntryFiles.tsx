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

/**
 * The file field of a form that adds an entry. `entryId` is null until the entry is stored: chosen files wait,
 * then go by themselves. Keep it on the screen until `pending` is 0 (card T-0111, "The file field in another dialog").
 */
export function EntryFilesField({ entryId, onSummaryChange }: { entryId: string | null; onSummaryChange: (summary: AttachmentsSummary) => void }) {
  const { t } = usePayrollTranslation();
  return (
    <>
      <Attachments ownerType={ENTRY_OWNER_TYPE} ownerId={entryId} onSummaryChange={onSummaryChange} />
      {/* Before a file is chosen: a medical or police paper is read by everybody named here. */}
      {entryId === null ? <p className="text-xs text-muted-foreground">{t('files.audience')}</p> : null}
    </>
  );
}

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
