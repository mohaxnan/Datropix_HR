import { useState } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { FormDialog } from '../FormDialog';
import { useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { ReasonField } from './ReasonField';
import { type ReviewDecision, type ReviewRow, reviewsApi } from './reviewsApi';
import { DECISIONS_OF, NOTE_MAX, decisionRefusal, toOpinionInput, validateOpinion } from './reviewsModel';
import { useSubjectLabel } from './reviewsUi';

/**
 * Keep an opinion received before the decision (for example from the person's manager: the company decides who is
 * asked, D3). It replaces an earlier one until the decision and decides nothing.
 */
export function OpinionDialog({
  row,
  onClose,
  onStale,
  onSaved,
}: {
  row: ReviewRow;
  onClose: () => void;
  onStale: () => void;
  onSaved: (row: ReviewRow) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const { pick } = useBilingual();
  const subject = useSubjectLabel();
  const [opinion, setOpinion] = useState<ReviewDecision | ''>(row.opinion?.opinion ?? '');
  const [note, setNote] = useState(row.opinion?.note ?? '');
  const [errors, setErrors] = useState<{ opinion?: string; note?: string }>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refusal, setRefusal] = useState<{ message: string; stale: boolean } | null>(null);
  const name = pick(row.full_name_ar, row.full_name_en);

  async function submit(): Promise<boolean> {
    setFailure(null);
    setRefusal(null);
    const found = validateOpinion(opinion, note);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const outcome = await callApi(() => reviewsApi.recordOpinion(client, toOpinionInput(row, opinion as ReviewDecision, note)));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const known = decisionRefusal(outcome.failure);
    if (known.errors.reason) {
      setErrors({ note: known.errors.reason });
      return true;
    }
    if (known.message) setRefusal({ message: known.message, stale: known.reread });
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('review.opinion.titleFor', { name })}
      description={t('review.opinion.description', { what: subject(row), date: dates.civil(row.due_date) })}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('review.opinion.submit')}
    >
      {refusal ? (
        <InlineMessage tone="warning" role="alert" className="flex flex-col gap-2">
          <p>{t(refusal.message, { date: dates.civil(row.due_date) })}</p>
          {refusal.stale ? (
            <p>
              <button type="button" className="font-medium underline outline-none focus-visible:ring-2 focus-visible:ring-ring" onClick={onStale}>
                {t('review.dialog.reread')}
              </button>
            </p>
          ) : null}
        </InlineMessage>
      ) : null}
      <fieldset className="flex flex-col gap-2">
        <legend className="mb-1 text-sm font-medium">
          {t('review.opinion.choice')}
          <span aria-hidden="true" className="text-danger-fg">
            {' '}*
          </span>
        </legend>
        {DECISIONS_OF[row.subject].map((choice) => (
          <label key={choice} className="flex min-h-(--control-height) items-center gap-2 text-sm">
            <input
              type="radio"
              name="opinion"
              className="size-4 accent-primary"
              checked={opinion === choice}
              aria-invalid={errors.opinion ? true : undefined}
              onChange={() => {
                setOpinion(choice);
                setErrors((prev) => ({ ...prev, opinion: undefined }));
              }}
            />
            {t(`review.decision.${choice}`)}
          </label>
        ))}
        {errors.opinion ? <p className="text-xs font-medium text-danger-fg">{t(errors.opinion)}</p> : null}
      </fieldset>
      <ReasonField
        label={t('review.opinion.note')}
        hint={t('review.opinion.noteHint', { max: NOTE_MAX })}
        error={errors.note ? t(errors.note, { max: NOTE_MAX }) : undefined}
        value={note}
        maxLength={NOTE_MAX}
        required={false}
        onChange={setNote}
      />
    </FormDialog>
  );
}
