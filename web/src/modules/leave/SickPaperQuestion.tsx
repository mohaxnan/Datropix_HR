import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { leaveApi } from './leaveApi';
import { type TypeVersionValues, toTypeVersionInput, typeToVersionValues, validateTypeVersion } from './leaveModel';
import type { LeaveType } from './leaveTypes';
import { useLeaveTranslation } from './useLeaveTranslation';

const ANSWERS = ['ALWAYS', 'AFTER', 'LESS'] as const;
type Answer = (typeof ANSWERS)[number];

/**
 * One calm question to a company that asked for no paper with a sick leave before T-0229: shall it? Nothing changes
 * until it is answered, and it is asked of nobody who cannot answer it.
 */
export function SickPaperQuestion({ types, onAnswered }: { types: readonly LeaveType[]; onAnswered: (text: string) => void }) {
  const { t } = useLeaveTranslation();
  const pick = usePick();
  const mayAnswer = usePermissions().can(PERMISSION.leaveManage);
  const [asking, setAsking] = useState<LeaveType | null>(null);
  const open = types.filter((type) => type.paper_choice_open);
  if (!mayAnswer || open.length === 0) return null;
  return (
    <>
      {open.map((type) => (
        <InlineMessage key={type.code} tone="info" className="mb-4">
          <p className="font-semibold">{t('sickPaper.title', { name: pick(type.name_ar, type.name_en) })}</p>
          <p>{t('sickPaper.text')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2 max-sm:h-11" onClick={() => setAsking(type)}>
            {t('sickPaper.open')}
          </Button>
        </InlineMessage>
      ))}
      {asking ? (
        <AnswerDialog
          type={asking}
          onClose={() => setAsking(null)}
          onAnswered={(text) => {
            setAsking(null);
            onAnswered(text);
          }}
        />
      ) : null}
    </>
  );
}

function AnswerDialog({ type, onClose, onAnswered }: { type: LeaveType; onClose: () => void; onAnswered: (text: string) => void }) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const pick = usePick();
  const [answer, setAnswer] = useState<Answer | null>(null);
  const [days, setDays] = useState('');
  const [error, setError] = useState<{ answer?: string; days?: string }>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  async function submit() {
    if (!answer) {
      setError({ answer: 'sickPaper.choose' });
      return true;
    }
    // The rule of today with another paper rule: a new version from today, like every change of a leave type.
    const values: TypeVersionValues = { ...typeToVersionValues(type, today), paper_rule: answer === 'AFTER' ? 'AFTER' : 'ALWAYS', paper_days: answer === 'AFTER' ? days : '' };
    const problem = answer === 'AFTER' ? validateTypeVersion(values).paper_days : undefined;
    setError({ days: problem });
    if (problem) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi<unknown>(() =>
      answer === 'LESS'
        ? client.PATCH('/v1/tenancy/settings', { body: { changes: [{ key: 'leave.sick_paper_less_chosen', value: true }] } })
        : leaveApi.createTypeVersion(client, type.code, toTypeVersionInput(values)),
    );
    setSaving(false);
    if (outcome.ok) onAnswered(t(`sickPaper.done.${answer}`, { n: days }));
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('sickPaper.title', { name: pick(type.name_ar, type.name_en) })}
      description={t('sickPaper.lead')}
      saving={saving}
      failure={failure}
      hasErrors={!!error.answer || !!error.days}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('sickPaper.save')}
      dismissLabel={t('sickPaper.later')}
    >
      <fieldset className="flex flex-col gap-3">
        <legend className="mb-1 text-sm font-medium">{t('sickPaper.question')}</legend>
        {ANSWERS.map((one) => (
          <label key={one} className="flex items-start gap-2 text-sm">
            <input
              type="radio"
              name="sick-paper"
              className="mt-1 size-4 shrink-0 accent-primary"
              aria-invalid={error.answer ? true : undefined}
              checked={answer === one}
              onChange={() => {
                setAnswer(one);
                setError({});
              }}
            />
            <span>
              <span className="font-medium">{t(`sickPaper.answer.${one}`)}</span>
              <span className="block text-muted-foreground">{t(`sickPaper.means.${one}`)}</span>
            </span>
          </label>
        ))}
        {error.answer ? <p className="text-xs font-medium text-danger-fg">{t(error.answer)}</p> : null}
      </fieldset>
      {answer === 'AFTER' ? (
        <Field label={t('types.field.paper_days')} required error={error.days ? t(error.days) : undefined}>
          {(control) => (
            <Input
              {...control}
              inputMode="numeric"
              dir="ltr"
              className="max-w-32"
              value={days}
              onChange={({ target }) => {
                setDays(target.value);
                setError({});
              }}
            />
          )}
        </Field>
      ) : null}
    </FormDialog>
  );
}

/** On the settings page, where a company that never opens its leave types meets the question too. */
export function SickPaperQuestionLoader() {
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => leaveApi.listTypes(client), [client]);
  const [said, setSaid] = useState<string | null>(null);
  if (said) {
    return (
      <InlineMessage tone="success" role="status" className="mb-4">
        {said}
      </InlineMessage>
    );
  }
  if (state.status !== 'ready') return null;
  return (
    <SickPaperQuestion
      types={state.data.items}
      onAnswered={(text) => {
        setSaid(text);
        reload();
      }}
    />
  );
}
