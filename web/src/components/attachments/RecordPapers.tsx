import { PaperclipIcon, TriangleAlertIcon } from 'lucide-react';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { AttachmentsDialog } from './AttachmentsDialog';
import { useAttachmentsTranslation } from './useAttachmentsTranslation';

/**
 * How many papers a saved record has, and the way to them (T-0208: loan, move, raise). Who may not open them
 * still sees how many there are; who may add gets a button also when there is none.
 */
export function RecordPapers({
  ownerType,
  ownerId,
  count = 0,
  unusable = 0,
  mayOpen,
  mayAdd,
  mayRemove,
  title,
  description,
  field,
  label,
  addLabel,
  onClosed,
}: {
  ownerType: string;
  ownerId: string;
  /** `file_count` and `unusable_file_count` of the record. */
  count?: number;
  unusable?: number;
  mayOpen: boolean;
  mayAdd: boolean;
  mayRemove: boolean;
  /** Names the record, for the dialog and for a screen reader. */
  title: string;
  description: string;
  field: string;
  /** What the papers are: it stands on the button, before their number. */
  label?: string;
  /** The button while there is no paper; "Add a paper" without it. */
  addLabel?: string;
  /** The dialog closed: the counts may have changed. */
  onClosed: () => void;
}) {
  const { t } = useAttachmentsTranslation();
  const [open, setOpen] = useState(false);
  const some = count + unusable > 0;
  const said = (
    <>
      {count === 0 ? label : label ? `${label}: ${count}` : t('record.count', { n: count })}{' '}
      {unusable > 0 ? (
        <span className="inline-flex items-center gap-1 text-warning-fg">
          <TriangleAlertIcon aria-hidden="true" className="size-3.5 shrink-0" />
          {t('record.unusable', { n: unusable })}
        </span>
      ) : null}
    </>
  );
  if (!mayOpen) return some ? <p className="text-sm text-muted-foreground">{said}</p> : null;
  if (!some && !mayAdd) return null;
  return (
    <>
      <Button type="button" size="sm" variant="outline" className="self-start max-sm:h-11" onClick={() => setOpen(true)}>
        <PaperclipIcon aria-hidden="true" />
        {some ? said : (label ?? addLabel ?? t('record.add'))} <span className="sr-only">{title}</span>
      </Button>
      {open ? (
        <AttachmentsDialog
          ownerType={ownerType}
          ownerId={ownerId}
          title={title}
          description={description}
          field={field}
          readOnly={!mayAdd}
          removal={mayRemove ? 'server' : 'none'}
          mayCheckAgain
          onClose={() => {
            setOpen(false);
            onClosed();
          }}
        />
      ) : null}
    </>
  );
}
