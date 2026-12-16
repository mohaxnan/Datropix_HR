import { MessageSquareWarningIcon } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { currentLocale } from '@/app/i18n';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { CheckboxField } from '@/modules/approvals/approvalsUi';
import { CustodyForm, type OnClose, textareaClasses, useSave } from './CustodyForm';
import { custodyApi } from './custodyApi';
import { type DisputeFormValues, REASON_MAX, validateDispute } from './custodyModel';
import { type Assignment, type CustodyUndertaking, DISPUTE_REASONS, type DisputeReason } from './custodyTypes';
import { ItemDetails } from './custodyUi';
import { useCustodyTranslation } from './useCustodyTranslation';

interface ReceiptProps {
  assignment: Assignment;
  onClose: OnClose;
  /** Confirmed or objected: the assignment as it is now. */
  onSaved: (assignment: Assignment) => void;
}

/**
 * The employee reads what was handed over to him, with the undertaking when the type needs one, and either
 * confirms the receipt or says what is wrong.
 */
export function ReceiptDialog(props: ReceiptProps) {
  const [objecting, setObjecting] = useState(false);
  return objecting ? <ObjectForm {...props} onBack={() => setObjecting(false)} /> : <ConfirmForm {...props} onObject={() => setObjecting(true)} />;
}

function ConfirmForm({ assignment, onClose, onSaved, onObject }: ReceiptProps & { onObject: () => void }) {
  const { t } = useCustodyTranslation();
  const { i18n } = useTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const form = useSave<{ accepted: boolean }>();
  // The type may have got an undertaking after this page was read: the server says so (REQUIRED).
  const [required, setRequired] = useState(!!assignment.undertaking_required);
  const [accepted, setAccepted] = useState(false);
  const [changed, setChanged] = useState(false);
  const { state, reload } = useApiLoad<CustodyUndertaking | null>(
    (): Promise<ClientResult<CustodyUndertaking | null>> =>
      required ? custodyApi.undertaking(client) : Promise.resolve({ data: null, response: new Response() }),
    [client, required],
  );
  const undertaking = state.status === 'ready' ? state.data : null;

  async function submit() {
    if (required && !accepted) {
      form.setErrors({ accepted: 'error.acceptFirst' });
      return true;
    }
    form.setErrors({});
    return form.save(
      async () => {
        const answer = await callApi(() => custodyApi.acknowledge(client, assignment.id, undertaking?.id));
        if (answer.ok) return answer;
        const about = answer.failure.details.find((detail) => detail.field === 'undertaking_id');
        if (about?.code === 'STALE') {
          // Never sent with the old text: he reads the new one first.
          setChanged(true);
          setAccepted(false);
          reload();
        } else if (about) setRequired(true);
        return answer;
      },
      onSaved,
      (field) => (field === 'undertaking_id' ? 'accepted' : undefined),
    );
  }

  const lines = [
    { label: t('field.conditionOut'), value: t(`condition.${assignment.condition_out}`) },
    { label: t('field.assignedOn'), value: dates.civil(assignment.assigned_on) },
    { label: t('field.accessories'), value: (assignment.accessories ?? []).join(t('common.comma')) || t('receipt.noAccessories') },
    ...(assignment.expected_return_on ? [{ label: t('field.expectedReturn'), value: dates.civil(assignment.expected_return_on) }] : []),
  ];
  return (
    <CustodyForm
      state={form}
      title={t('receipt.title')}
      description={t('receipt.hint')}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('receipt.confirm')}
      dismissLabel={t('receipt.later')}
      hideSubmit={required && !undertaking}
    >
      <div className="rounded-card border border-border p-4">
        <p className="font-semibold wrap-anywhere">{assignment.asset_name}</p>
        <p className="text-sm text-muted-foreground">
          <ItemDetails item={assignment} />
        </p>
        <dl className="mt-3 grid gap-x-6 gap-y-2 text-sm sm:grid-cols-2">
          {lines.map(({ label, value }) => (
            <div key={label}>
              <dt className="text-xs text-muted-foreground">{label}</dt>
              <dd className="wrap-anywhere">{value}</dd>
            </div>
          ))}
        </dl>
      </div>
      {required ? (
        <section aria-label={t('receipt.undertaking')} className="flex flex-col gap-2">
          <h3 className="text-sm font-semibold">{t('receipt.undertaking')}</h3>
          {changed ? (
            <InlineMessage tone="warning" role="alert">
              {t('receipt.changed')}
            </InlineMessage>
          ) : null}
          {state.status === 'loading' ? (
            <LoadingState lines={2} />
          ) : state.status === 'failed' ? (
            <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />
          ) : undertaking ? (
            <>
              <p className="rounded-card border border-border bg-muted p-3 text-sm whitespace-pre-line wrap-anywhere">
                {currentLocale(i18n) === 'ar' ? undertaking.text_ar : undertaking.text_en}
              </p>
              <CheckboxField name="accepted" label={t('receipt.accept')} checked={accepted} onChange={setAccepted} />
              {form.errors.accepted && !accepted ? <p className="text-xs font-medium text-danger-fg">{t('error.acceptFirst')}</p> : null}
            </>
          ) : null}
        </section>
      ) : null}
      <div>
        <Button type="button" variant="outline" className="max-sm:h-11 max-sm:w-full" disabled={form.saving} onClick={onObject}>
          <MessageSquareWarningIcon aria-hidden="true" />
          {t('receipt.object')}
        </Button>
        <p className="mt-1 text-xs text-muted-foreground">{t('receipt.objectHint')}</p>
      </div>
    </CustodyForm>
  );
}

function ObjectForm({ assignment, onClose, onSaved, onBack }: ReceiptProps & { onBack: () => void }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const [values, setValues] = useState<DisputeFormValues>({ reason: '', note: '' });
  const form = useSave<DisputeFormValues>();
  const err = (key: keyof DisputeFormValues) => (form.errors[key] ? t(form.errors[key]!) : undefined);

  async function submit() {
    const { errors, body } = validateDispute(values);
    form.setErrors(errors);
    if (!body) return true;
    return form.save(() => callApi(() => custodyApi.dispute(client, assignment.id, body)), onSaved);
  }

  return (
    <CustodyForm
      state={form}
      title={t('dispute.title', { name: assignment.asset_name })}
      description={t('dispute.hint')}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('dispute.submit')}
    >
      <Field label={t('dispute.what')} required error={err('reason')}>
        {(control) => (
          <Select {...control} name="reason" value={values.reason} onChange={(event) => setValues({ ...values, reason: event.target.value as DisputeReason | '' })}>
            <option value="">{t('dispute.pick')}</option>
            {DISPUTE_REASONS.map((reason) => (
              <option key={reason} value={reason}>
                {t(`dispute.reason.${reason}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      <Field label={t('dispute.note')} hint={t('dispute.noteHint')} required={values.reason === 'OTHER'} error={err('note')}>
        {(control) => (
          <textarea
            {...control}
            name="note"
            rows={3}
            maxLength={REASON_MAX}
            className={textareaClasses}
            value={values.note}
            onChange={(event) => setValues({ ...values, note: event.target.value })}
          />
        )}
      </Field>
      <div>
        <Button type="button" variant="link" className="h-auto px-0" disabled={form.saving} onClick={onBack}>
          {t('dispute.back')}
        </Button>
      </div>
    </CustodyForm>
  );
}
