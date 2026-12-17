import { PaperclipIcon } from 'lucide-react';
import { useId } from 'react';
import { Attachments, type HeldFile, UNSENT_OWNER_TYPE } from '@/components/attachments';
import { useAttachmentsTranslation } from '@/components/attachments/useAttachmentsTranslation';
import type { FormField } from '../approvalsTypes';
import { usePick } from '../approvalsUi';
import { useApprovalsTranslation } from '../useApprovalsTranslation';
import type { FilesValue } from './formModel';

/** The code approvals registered for the files of a sent request: `approvals::request_files::REQUEST_OWNER_TYPE`. */
export const REQUEST_OWNER_TYPE = 'approval_request';

/**
 * A file field (T-0208). The files go to the server while the form is still open and belong to its sender only; the
 * request takes them over when it is sent. Of a returned request (`requestId`) the files sent before are listed
 * first: one that is taken out here is removed only when the request is sent again.
 */
export function FileAnswer({
  field,
  value,
  error,
  requestId,
  onChange,
}: {
  field: FormField;
  value: FilesValue;
  error?: string;
  requestId?: string;
  onChange: (value: FilesValue) => void;
}) {
  const { t } = useApprovalsTranslation();
  const pick = usePick();
  const label = pick(field.label_ar, field.label_en);
  const help = pick(field.help_ar ?? '', field.help_en ?? '') || undefined;
  const max = field.max_files ?? 1;
  const kept = requestId && value.kept.length > 0;
  const fresh = (
    <Attachments
      ownerType={UNSENT_OWNER_TYPE}
      ownerId={value.owner}
      title={kept ? t('rd.answer.files_new', { name: label }) : label}
      help={kept ? undefined : help}
      required={!!field.required && !kept}
      error={error}
      max={Math.max(0, max - value.kept.length)}
      // Told again when the field comes back on the screen: only a real change may clear its error.
      onFilesChange={(files: readonly HeldFile[]) => {
        if (JSON.stringify(files) !== JSON.stringify(value.files)) onChange({ ...value, files });
      }}
    />
  );
  if (!kept) return fresh;
  return (
    <div className="flex flex-col gap-3">
      <Attachments
        ownerType={REQUEST_OWNER_TYPE}
        ownerId={requestId}
        title={t('rd.answer.files_sent', { name: label })}
        help={help}
        readOnly
        mayCheckAgain
        only={value.kept}
        removal={(id) => onChange({ ...value, kept: value.kept.filter((one) => one !== id) })}
      />
      {/* Every place is taken by a file sent before: taking one out makes room. */}
      {value.kept.length < max || value.files.length > 0 ? (
        fresh
      ) : error ? (
        <p role="alert" className="text-xs font-medium text-danger-fg">
          {error}
        </p>
      ) : null}
    </div>
  );
}

/** Where nothing may be sent (the preview and the test of the designer): what the sender will find there. */
export function FileAnswerSample({ field }: { field: FormField }) {
  const { t } = useApprovalsTranslation();
  const { t: ta } = useAttachmentsTranslation();
  const pick = usePick();
  const id = useId();
  const help = pick(field.help_ar ?? '', field.help_en ?? '');
  return (
    <div role="group" aria-labelledby={id} className="flex flex-col gap-1 rounded-card border border-border bg-card p-4">
      <p id={id} className="text-sm font-medium">
        {pick(field.label_ar, field.label_en)}
        {field.required ? (
          <span aria-hidden="true" className="text-danger-fg">
            {' '}*
          </span>
        ) : null}
      </p>
      {help ? <p className="text-xs text-muted-foreground">{help}</p> : null}
      <p className="text-xs text-muted-foreground">{ta('hint', { n: field.max_files ?? 1 })}</p>
      <p className="flex items-center gap-1.5 text-sm text-muted-foreground">
        <PaperclipIcon aria-hidden="true" className="size-4 shrink-0" />
        {t('rd.answer.files_sample')}
      </p>
    </div>
  );
}
