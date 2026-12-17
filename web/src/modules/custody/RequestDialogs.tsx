import { useState } from 'react';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { CustodyForm, type OnClose, textareaClasses, useSave } from './CustodyForm';
import { custodyApi } from './custodyApi';
import { REASON_MAX, type RequestFormValues, proposedReturn, validateRequest } from './custodyModel';
import type { Assignment, CustodyRequest } from './custodyTypes';
import { useTypeName } from './custodyUi';
import { useCustodyTranslation } from './useCustodyTranslation';

/** The employee asks for an item of a type, or (with `assignment`) to give one back. */
export function AskDialog({ assignment, onClose, onSaved }: { assignment?: Assignment; onClose: OnClose; onSaved: (request: CustodyRequest) => void }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const typeName = useTypeName();
  const list = useApiLoad(() => custodyApi.types(client), [client]);
  const types = list.state.status === 'ready' ? list.state.data.items.filter((type) => type.active) : [];
  const [values, setValues] = useState<RequestFormValues>({ type_id: '', wanted_on: today, expected_return_on: '', reason: '' });
  /** Null until changed by hand: the usual time of the type is proposed. */
  const [returnOn, setReturnOn] = useState<string | null>(null);
  const form = useSave<RequestFormValues>();
  const set = (key: keyof RequestFormValues, value: string) => setValues((current) => ({ ...current, [key]: value }));
  const err = (key: keyof RequestFormValues) => (form.errors[key] ? t(form.errors[key]!) : undefined);
  const months = types.find((type) => type.id === values.type_id)?.return_months ?? null;
  const shown = { ...values, expected_return_on: returnOn ?? proposedReturn(values.wanted_on, months) };

  async function submit() {
    const { errors, body } = validateRequest(shown, { today, assignmentId: assignment?.id });
    form.setErrors(errors);
    if (!body) return true;
    return form.save(() => callApi(() => custodyApi.createRequest(client, body)), onSaved);
  }

  return (
    <CustodyForm
      state={form}
      title={assignment ? t('ask.returnTitle', { name: assignment.asset_name }) : t('ask.title')}
      description={t(assignment ? 'ask.returnHint' : 'ask.hint')}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('ask.submit')}
    >
      {assignment ? null : (
        <Field label={t('ask.type')} required error={err('type_id')} hint={list.state.status === 'failed' ? t('ask.typesFailed') : undefined}>
          {(control) => (
            <Select {...control} name="type_id" value={values.type_id} onChange={(event) => set('type_id', event.target.value)}>
              <option value="">{list.state.status === 'loading' ? t('common.loading') : t('ask.pickType')}</option>
              {types.map((type) => (
                <option key={type.id} value={type.id}>
                  {typeName(type)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      )}
      <Field label={t(assignment ? 'ask.returnOn' : 'ask.wantedOn')} required error={err('wanted_on')}>
        {(control) => <Input {...control} type="date" name="wanted_on" min={today} value={values.wanted_on} onChange={(event) => set('wanted_on', event.target.value)} />}
      </Field>
      {assignment ? null : (
        <Field label={t('field.expectedReturn')} hint={t('field.expectedReturnHint')} error={err('expected_return_on')}>
          {(control) => (
            <Input
              {...control}
              type="date"
              name="expected_return_on"
              min={values.wanted_on}
              value={shown.expected_return_on}
              onChange={(event) => setReturnOn(event.target.value)}
            />
          )}
        </Field>
      )}
      <Field label={t('ask.reason')} hint={t(assignment ? 'ask.returnReasonHint' : 'ask.reasonHint')} error={err('reason')}>
        {(control) => (
          <textarea
            {...control}
            name="reason"
            rows={3}
            maxLength={REASON_MAX}
            className={textareaClasses}
            value={values.reason}
            onChange={(event) => set('reason', event.target.value)}
          />
        )}
      </Field>
    </CustodyForm>
  );
}

/** Take back a request that waits for the hand-over or the collection: the employee himself, or HR (`byHr`). */
export function WithdrawDialog({
  request,
  byHr = false,
  onClose,
  onSaved,
}: {
  request: CustodyRequest;
  byHr?: boolean;
  onClose: OnClose;
  onSaved: (request: CustodyRequest) => void;
}) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const [reason, setReason] = useState('');
  const form = useSave<{ reason: string }>();
  const who = byHr ? 'hr' : request.kind === 'RETURN' ? 'return' : 'issue';
  return (
    <CustodyForm
      state={form}
      title={t(byHr ? 'withdraw.titleHr' : 'withdraw.title')}
      description={t(`withdraw.hint.${who}`)}
      onClose={onClose}
      onSubmit={() => form.save(() => callApi(() => custodyApi.cancelRequest(client, request.id, byHr ? reason.trim() || null : null)), onSaved)}
      submitLabel={t(byHr ? 'withdraw.submitHr' : 'withdraw.submit')}
      submitVariant="destructive"
      dismissLabel={t('withdraw.keep')}
    >
      {byHr ? (
        <Field label={t('withdraw.reason')} hint={t('withdraw.reasonHint')} error={form.errors.reason ? t(form.errors.reason) : undefined}>
          {(control) => (
            <textarea {...control} name="reason" rows={3} maxLength={REASON_MAX} className={textareaClasses} value={reason} onChange={(event) => setReason(event.target.value)} />
          )}
        </Field>
      ) : null}
    </CustodyForm>
  );
}
