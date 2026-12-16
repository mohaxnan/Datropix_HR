import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { Attachments, type AttachmentsProps, type AttachmentsSummary } from '.';
import { useAttachmentsTranslation } from './useAttachmentsTranslation';

/** The files of one saved record in a dialog (T-0208). It stays open while a file is on its way: leaving would stop it. */
export function AttachmentsDialog({
  title,
  description,
  field,
  onClose,
  ...files
}: Pick<AttachmentsProps, 'ownerType' | 'readOnly' | 'removal' | 'mayCheckAgain'> & {
  ownerId: string;
  title: string;
  /** Who may open the files, and what can be done with them here. */
  description: string;
  /** What the files are: the title of the control. */
  field: string;
  onClose: () => void;
}) {
  const { t } = useAttachmentsTranslation();
  const [opener] = useState(() => document.activeElement);
  const [summary, setSummary] = useState<AttachmentsSummary | null>(null);
  const uploading = summary !== null && summary.pending > 0;
  return (
    <Dialog open onOpenChange={(open) => (!open && !uploading ? onClose() : undefined)}>
      <DialogContent
        closeLabel={t('dialog.close')}
        // Opened from state, not from a Radix trigger: the button that opened it gets the focus back here.
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
        }}
      >
        <DialogTitle>{title}</DialogTitle>
        <DialogDescription>{description}</DialogDescription>
        <Attachments {...files} title={field} onSummaryChange={setSummary} />
        <p role="status" className="text-sm text-muted-foreground empty:hidden">
          {uploading ? t('dialog.wait') : null}
        </p>
        <DialogFooter>
          <Button type="button" variant="outline" disabled={uploading} onClick={onClose}>
            {t('dialog.close')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
