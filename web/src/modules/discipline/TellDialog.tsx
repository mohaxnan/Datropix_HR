import { useState } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { disciplineApi } from './disciplineApi';
import type { Violation } from './disciplineTypes';
import { useDisciplineTranslation } from './useDisciplineTranslation';

/** Why it cannot be said now; the record is then read again when the dialog closes. */
const REFUSALS = ['ALREADY_TOLD', 'NOT_TOLD_BY_HR', 'VIOLATION_NOT_PENDING', 'DISCOVERED_OVER_30_DAYS_AGO', 'OWN_VIOLATION_RECORD'] as const;

/**
 * "The employee was told" (T-0327): asked first, because he sees the violation from then on and his days to answer
 * begin. It keeps who said so and when, and is no written notice: the text does not claim one.
 */
export function TellDialog({ id, employeeName, onClose, onDone }: { id: string; employeeName: string; /** `refused`: the record is not what the page shows. */ onClose: (refused: boolean) => void; onDone: (violation: Violation) => void }) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refusal, setRefusal] = useState<(typeof REFUSALS)[number] | null>(null);
  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => disciplineApi.told(client, id));
    setSaving(false);
    if (outcome.ok) onDone(outcome.data);
    else {
      const known = REFUSALS.find((code) => outcome.failure.details.some((detail) => detail.code === code));
      if (known) setRefusal(known);
      else setFailure(outcome.failure);
    }
    return false;
  }
  return (
    <FormDialog
      title={t('telling.title', { name: employeeName })}
      description={t('telling.question')}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={() => onClose(refusal !== null)}
      onSubmit={submit}
      submitLabel={t('telling.submit')}
      dismissLabel={t(refusal ? 'telling.close' : 'telling.notYet')}
      hideSubmit={refusal !== null}
    >
      {refusal ? (
        <InlineMessage tone="danger" role="alert">
          {t(`telling.refused.${refusal}`)}
        </InlineMessage>
      ) : (
        <>
          <ul className="flex list-disc flex-col gap-1 ps-5 text-sm">
            <li>{t('telling.seesIt')}</li>
            <li>{t('telling.daysBegin')}</li>
            <li>{t('telling.noUndo')}</li>
          </ul>
          <p className="text-sm text-muted-foreground">{t('telling.proof')}</p>
        </>
      )}
    </FormDialog>
  );
}
