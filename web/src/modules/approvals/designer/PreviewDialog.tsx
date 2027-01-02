import { useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { approvalsApi } from '../approvalsApi';
import type { FormField, RequestType } from '../approvalsTypes';
import { usePick } from '../approvalsUi';
import { useApprovalsTranslation } from '../useApprovalsTranslation';
import { isBuiltIn, useNarrow } from './designerUi';
import { type FormValues, initialValues } from './formModel';
import { RequestFormFields } from './RequestFormFields';

/** The form as the employee sees it: title, description, fields (they work), a send button that does nothing. */
export function FormPreview({
  type,
  fields,
  idPrefix = 'preview',
}: {
  type: Pick<RequestType, 'name_ar' | 'name_en' | 'description_ar' | 'description_en'>;
  fields: readonly FormField[];
  idPrefix?: string;
}) {
  const { t } = useApprovalsTranslation();
  const pick = usePick();
  const today = useTodayCivilDate();
  const [values, setValues] = useState<FormValues>(() => initialValues(fields));
  const description = pick(type.description_ar ?? '', type.description_en ?? '');
  // New fields added while the preview is open start empty.
  const merged = { ...initialValues(fields), ...values };
  return (
    <div className="flex flex-col gap-4">
      <p className="text-base font-semibold">{pick(type.name_ar, type.name_en)}</p>
      {description ? <p className="rounded-input bg-muted p-3 text-sm">{description}</p> : null}
      {fields.length === 0 ? <p className="text-sm text-muted-foreground">{t('rd.preview_empty')}</p> : null}
      <RequestFormFields
        fields={fields.filter((field) => field.key)}
        values={merged}
        errors={{}}
        today={today}
        idPrefix={idPrefix}
        readOnly
        onChange={(key, value) => setValues((prev) => ({ ...prev, [key]: value }))}
      />
      <Button type="button" disabled className="self-start">
        {t('rd.form.send')}
      </Button>
    </div>
  );
}

/**
 * «معاينة كما يراه الموظف» in a dialog (a full-screen sheet below 640 px). Loads the `version` of the form
 * (`published` from the list; `draft` from the designer) unless the fields are given.
 */
export function PreviewDialog({
  type,
  version,
  fields: given,
  onClose,
}: {
  type: RequestType;
  version: 'draft' | 'published';
  fields?: readonly FormField[];
  onClose: () => void;
}) {
  const { t } = useApprovalsTranslation();
  const narrow = useNarrow();
  // A built-in type asks nothing of its own: fields stored on it before are not in use (T-0236).
  const fields = given ?? (isBuiltIn(type) ? [] : undefined);
  const Content = narrow ? DrawerContent : DialogContent;
  return (
    <Dialog open onOpenChange={(open) => (!open ? onClose() : undefined)}>
      <Content closeLabel={t('common.close')} className={narrow ? 'max-w-none overflow-y-auto p-4' : 'max-w-2xl'}>
        <DialogTitle>{t('rd.preview')}</DialogTitle>
        <DialogDescription>{t('rd.preview_note')}</DialogDescription>
        {fields ? <FormPreview type={type} fields={fields} /> : <LoadedPreview type={type} version={version} />}
      </Content>
    </Dialog>
  );
}

function LoadedPreview({ type, version }: { type: RequestType; version: 'draft' | 'published' }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  // A type that was never published has no published form: show its draft instead.
  const wanted = version === 'published' && type.published_form_version === null ? 'draft' : version;
  const form = useApiLoad(() => approvalsApi.getForm(client, type.id, wanted), [client, type.id, wanted]);
  if (form.state.status === 'loading') return <LoadingState lines={4} />;
  if (form.state.status === 'failed') {
    // A type without any form (built-in, nothing added) answers 404: an empty form.
    if (form.state.failure.code === 'NOT_FOUND') return <FormPreview type={type} fields={[]} />;
    return <ApiFailureState failure={form.state.failure} onRetry={form.reload} />;
  }
  return (
    <>
      {wanted === 'draft' && version === 'published' ? <p className="text-xs text-muted-foreground">{t('rd.preview_draft_note')}</p> : null}
      <FormPreview type={type} fields={form.state.data.fields} />
    </>
  );
}
