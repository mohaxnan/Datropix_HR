import { type ReactNode, useRef, useState } from 'react';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { newEntryKey } from '../entryMonth';
import { payrollApi } from '../payrollApi';
import { formatSar } from '../payrollModel';
import type { PayrollRun } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { useWho } from '../payments/paymentsUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import {
  MAX_AMOUNTS,
  type OutsidePaymentItem,
  type OutsidePayments,
  type RecordErrors,
  earliestDay,
  keyOfItem,
  mayOn,
  recordErrors,
  recordInput,
  refusedItems,
  serverErrors,
  sumOfItems,
  takeBackInput,
  takeBackProblem,
  wholeRefusalOf,
} from './outsidePaymentsModel';
import { useItemText } from './outsidePaymentsUi';

export interface ByHandDialogProps {
  run: PayrollRun;
  /** The chosen amounts as they are now: after a refusal the list is read again and these follow it. */
  items: readonly OutsidePaymentItem[];
  onClose: () => void;
  onSaved: (answer: OutsidePayments, sent: readonly OutsidePaymentItem[]) => void;
  /** false = the list could not be read, so what the page shows is old. */
  onReread: () => Promise<boolean>;
  /** Shows the page anew, with its own state when it cannot be read. */
  onReload: () => void;
}

/** One change for several amounts, all or none. Each refused one is named with what the list says now. */
function useByHandSave({ items, onClose, onSaved, onReread, onReload }: ByHandDialogProps) {
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [whole, setWhole] = useState<string | null>(null);
  const [refused, setRefused] = useState<ReadonlyMap<string, string>>(new Map());
  /** The last save got no answer: it may be stored. */
  const [unsure, setUnsure] = useState(false);
  /** It was refused, and the list could not be read after it: nothing here says what is true now, so nothing more is offered (s3m4-2). */
  const [unread, setUnread] = useState(false);
  const busy = useRef(false);

  /** The errors of the fields, when it was refused for them. */
  async function save(sent: readonly OutsidePaymentItem[], send: () => Promise<ClientResult<OutsidePayments>>): Promise<ReturnType<typeof serverErrors>> {
    // A second press before the screen was drawn again.
    if (busy.current) return {};
    busy.current = true;
    setSaving(true);
    setFailure(null);
    setWhole(null);
    setRefused(new Map());
    const outcome = await callApi(send);
    if (outcome.ok) {
      onSaved(outcome.data, sent);
      return {};
    }
    const { details, code } = outcome.failure;
    const named = refusedItems(details, sent);
    const reason = wholeRefusalOf(details);
    const fields = serverErrors(details);
    if (named.size > 0 || reason) setUnread(!(await onReread()));
    busy.current = false;
    setSaving(false);
    setUnsure(['NETWORK', 'INTERNAL', 'SERVICE_UNAVAILABLE'].includes(code));
    if (named.size > 0) setRefused(named);
    else if (reason) setWhole(reason);
    else if (Object.keys(fields).length === 0) setFailure(outcome.failure);
    return fields;
  }

  return {
    saving,
    failure,
    whole,
    unsure,
    unread,
    refused: items.flatMap((item) => (refused.has(keyOfItem(item)) ? [{ item, code: refused.get(keyOfItem(item))! }] : [])),
    save,
    close() {
      onClose();
      if (unread) onReload();
      else if (unsure) void onReread();
    },
  };
}

/** Why nothing was saved: amount by amount, with what is true now. */
function Refusals({ save }: { save: ReturnType<typeof useByHandSave> }) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const who = useWho();
  const textOf = useItemText();
  const say = ({ item, code }: (typeof save.refused)[number]): ReactNode => {
    const what = textOf(item);
    if (save.unread && ['ALREADY_PAID', 'STALE'].includes(code)) return t(`byHand.unreadAfter.${code}`, { what });
    if (code === 'ALREADY_PAID' && item.payment) {
      return t('byHand.refused.ALREADY_PAID', { what, date: dates.civil(item.payment.paid_on), by: who(item.payment.recorded_by), at: dates.instant(item.payment.recorded_at) });
    }
    if (['OWN_AMOUNT', 'NOTHING_TO_PAY', 'NOT_IN_RUN', 'DUPLICATE'].includes(code)) return t(`byHand.refused.${code}`, { what });
    return t('byHand.refused.STALE', { what, amount: formatSar(item.amount), status: t(`byHand.status.${item.status}`) });
  };
  return (
    <>
      {save.whole ? (
        <InlineMessage tone="danger" role="alert">
          {t(save.whole, { max: MAX_AMOUNTS })}
        </InlineMessage>
      ) : null}
      {save.refused.length > 0 ? (
        <InlineMessage tone="danger" role="alert">
          <p className="font-semibold">{t('payments.refused.title')}</p>
          <ul className="list-disc ps-5">
            {save.refused.map((one) => (
              <li key={keyOfItem(one.item)}>{say(one)}</li>
            ))}
          </ul>
        </InlineMessage>
      ) : null}
      {save.unread ? (
        <InlineMessage tone="warning" role="alert">
          {t('byHand.unreadAfter.list')}
        </InlineMessage>
      ) : null}
      {save.unsure && !save.saving ? (
        <InlineMessage tone="warning" role="alert">
          {t('payments.unsure')}
        </InlineMessage>
      ) : null}
    </>
  );
}

/** What the form is about: one amount in words, or how many and, on request, which. */
function Amounts({ items }: { items: readonly OutsidePaymentItem[] }) {
  const { t } = usePayrollTranslation();
  const textOf = useItemText();
  if (items.length < 2) return null;
  return (
    <details className="text-sm">
      <summary className="cursor-pointer rounded-input py-2 font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring">{t('byHand.which')}</summary>
      <ul className="max-h-40 overflow-y-auto">
        {items.map((item) => (
          <li key={keyOfItem(item)} className="flex justify-between gap-3 py-1">
            <span>{textOf(item)}</span>
            <Sar halalas={item.amount} />
          </li>
        ))}
      </ul>
    </details>
  );
}

function useDescription(items: readonly OutsidePaymentItem[]): ReactNode {
  const { t } = usePayrollTranslation();
  const textOf = useItemText();
  return (
    <>
      {items.length === 1 ? textOf(items[0]!) : t('byHand.count', { count: items.length })} · <Sar halalas={sumOfItems(items)} unit />
    </>
  );
}

function TooMany() {
  const { t } = usePayrollTranslation();
  return (
    <InlineMessage tone="danger" role="alert">
      {t('byHand.refused.TOO_MANY', { max: MAX_AMOUNTS })}
    </InlineMessage>
  );
}

/** "These amounts were handed over": one day and one number for all of them. */
export function RecordByHandDialog(props: ByHandDialogProps) {
  const { run, items } = props;
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const month = useMonthLabel()(run.month);
  const [values, setValues] = useState({ paid_on: today, reference: '' });
  const [errors, setErrors] = useState<RecordErrors>({});
  const save = useByHandSave(props);
  /** One key per content: the same save sent again is stored once. */
  const key = useRef<{ key: string; content: string } | null>(null);
  // A refused amount that somebody else recorded is out by itself.
  const payable = items.filter((item) => mayOn(item, 'RECORD'));
  const tooMany = payable.length > MAX_AMOUNTS;

  function set(part: Partial<typeof values>) {
    setValues((prev) => ({ ...prev, ...part }));
    setErrors((prev) => ({ ...prev, ...Object.fromEntries(Object.keys(part).map((name) => [name, undefined])) }));
  }

  async function submit() {
    if (payable.length === 0 || tooMany || save.unread) return false;
    const wrong = recordErrors(values, today, run.month);
    setErrors(wrong);
    if (Object.keys(wrong).length > 0) return true;
    const content = JSON.stringify(recordInput(payable, values, ''));
    if (key.current?.content !== content) key.current = { key: newEntryKey(), content };
    const body = recordInput(payable, values, key.current.key);
    const said = await save.save(payable, () => payrollApi.recordOutsidePayments(client, run.id, body));
    setErrors(said);
    return Object.keys(said).length > 0;
  }

  return (
    <FormDialog
      title={t('byHand.record.title', { month })}
      description={useDescription(payable)}
      saving={save.saving}
      failure={save.failure}
      denied={t('byHand.denied')}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={save.close}
      onSubmit={submit}
      submitLabel={t(save.refused.length > 0 ? 'byHand.record.rest' : 'byHand.record.save', { amount: formatSar(sumOfItems(payable)) })}
      hideSubmit={payable.length === 0 || tooMany || save.unread}
      stickyActions
    >
      <Refusals save={save} />
      {tooMany ? <TooMany /> : null}
      <InlineMessage tone="info">{t('payments.recordOnly')}</InlineMessage>
      <Amounts items={payable} />
      <Field label={t('byHand.date')} required error={errors.paid_on ? t(errors.paid_on) : undefined}>
        {(control) => <Input {...control} type="date" min={earliestDay(run.month)} max={today} value={values.paid_on} onChange={({ target }) => set({ paid_on: target.value })} />}
      </Field>
      <Field label={t('byHand.reference')} hint={t('byHand.referenceHint')} error={errors.reference ? t(errors.reference) : undefined}>
        {(control) => <Input {...control} dir="ltr" value={values.reference} onChange={({ target }) => set({ reference: target.value })} />}
      </Field>
    </FormDialog>
  );
}

/** Takes a wrong record back: the amount is due again, and no money comes back by it. */
export function TakeBackDialog(props: ByHandDialogProps) {
  const { run, items } = props;
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const month = useMonthLabel()(run.month);
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string | undefined>();
  const save = useByHandSave(props);
  /** The records that were chosen: one that a colleague made meanwhile for the same amount is not undone with them. */
  const [chosen] = useState(() => new Set(items.map(({ payment }) => payment?.id)));
  const standing = items.filter((item) => mayOn(item, 'TAKE_BACK') && chosen.has(item.payment?.id));
  const tooMany = standing.length > MAX_AMOUNTS;

  async function submit() {
    if (standing.length === 0 || tooMany || save.unread) return false;
    const problem = takeBackProblem(reason);
    setError(problem);
    if (problem) return true;
    const said = await save.save(standing, () => payrollApi.takeBackOutsidePayments(client, run.id, takeBackInput(standing, reason)));
    setError(said.reason);
    return !!said.reason;
  }

  return (
    <FormDialog
      title={t('byHand.back.title', { month })}
      description={useDescription(standing)}
      saving={save.saving}
      failure={save.failure}
      denied={t('byHand.denied')}
      hasErrors={!!error}
      onClose={save.close}
      onSubmit={submit}
      submitLabel={t('byHand.back.save')}
      submitVariant="destructive"
      hideSubmit={standing.length === 0 || tooMany || save.unread}
    >
      <Refusals save={save} />
      {tooMany ? <TooMany /> : null}
      <p className="text-sm">{t('byHand.back.text')}</p>
      <Amounts items={standing} />
      <Field label={t('byHand.back.reason')} required error={error ? t(error) : undefined}>
        {(control) => (
          <Input
            {...control}
            value={reason}
            onChange={({ target }) => {
              setReason(target.value);
              setError(undefined);
            }}
          />
        )}
      </Field>
    </FormDialog>
  );
}
