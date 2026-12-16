import { useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { FormDialog } from '../FormDialog';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { draftsApi } from './draftsApi';

/** Asks before an unfinished person is deleted for good. One that is gone already counts as deleted. */
export function DiscardDialog({ id, name, onClose, onDone }: { id: string; name: string | null; onClose: () => void; onDone: () => void }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => draftsApi.discard(client, id));
    setSaving(false);
    if (outcome.ok || outcome.failure.code === 'NOT_FOUND') onDone();
    else setFailure(outcome.failure);
    return false;
  }
  return (
    <FormDialog
      title={name ? t('draft.discard.title', { name }) : t('draft.discard.titleNoName')}
      description={t('draft.discard.text')}
      saving={saving}
      failure={failure}
      hasErrors={false}
      submitLabel={t('draft.discard.confirm')}
      submitVariant="destructive"
      cancelLabel={t('draft.discard.keep')}
      onClose={onClose}
      onSubmit={submit}
    />
  );
}
