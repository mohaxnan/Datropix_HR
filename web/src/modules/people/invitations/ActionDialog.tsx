import { useState } from 'react';
import { useApiClient } from '@/lib/api';
import type { ApiFailure } from '@/lib/apiResult';
import { FormDialog } from '../FormDialog';
import { useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { type BulkOutcome, refusalOf, runBulk } from './invitationsApi';
import type { InvitationRow } from './invitationsModel';
import { ServiceDown, useRowName } from './invitationUi';

/** Asks before an invitation is sent again or cancelled, for one person or several. */
export function ActionDialog({
  kind,
  rows,
  onClose,
  onDone,
}: {
  kind: 'resend' | 'cancel';
  rows: readonly InvitationRow[];
  onClose: () => void;
  onDone: (outcome: BulkOutcome) => void;
}) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const client = useApiClient();
  const nameOf = useRowName();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function submit(): Promise<boolean> {
    setSaving(true);
    setFailure(null);
    const outcome = await runBulk(client, { kind }, rows.map((row) => row.id));
    setSaving(false);
    // Nothing was done for sure: the dialog stays, with what went wrong.
    const refusal = refusalOf(outcome);
    if (refusal) setFailure(refusal);
    else onDone(outcome);
    return false;
  }

  const down = failure?.code === 'SERVICE_UNAVAILABLE';
  return (
    <FormDialog
      title={t(`invitations.${kind}.title`, { count: rows.length })}
      saving={saving}
      failure={down ? null : failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(`invitations.${kind}.submit`, { count: rows.length })}
      submitVariant={kind === 'cancel' ? 'destructive' : 'default'}
      cancelLabel={t('common.back')}
    >
      {down ? <ServiceDown /> : null}
      <p className="max-h-32 overflow-y-auto text-sm font-medium">{rows.map(nameOf).join(pick('، ', ', '))}</p>
      <p className="text-sm">{t(`invitations.${kind}.body`)}</p>
      {/* Cancelling the invitation of somebody who is still being entered also closes his own form. */}
      {kind === 'cancel' && rows.some((row) => row.subject === 'DRAFT') ? <p className="text-sm">{t('invitations.cancel.draft')}</p> : null}
    </FormDialog>
  );
}
