import { instantToCivilDate } from '@datropix/date-utils';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { type ApiFailure, type CallOutcome, type ClientResult, callApi } from '@/lib/apiResult';
import { useApiClient } from '@/lib/api';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { newEntryKey } from '../entryMonth';
import { payrollApi } from '../payrollApi';
import { formatSar } from '../payrollModel';
import type { PayrollRun } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import {
  MAX_PAYMENTS,
  BANK_ONLY,
  type PayErrors,
  type PayValues,
  type PayoutMethod,
  type RunPaymentItem,
  type RunPayments,
  payBody,
  payServerErrors,
  reasonProblem,
  refusedPeople,
  sumOf,
  undoBody,
  wholeRefusal,
} from './paymentsModel';
import type { PaymentStep } from './paymentSteps';
import { useWho } from './paymentsUi';

type NameOf = (item: RunPaymentItem) => string;

export interface PaymentDialogProps {
  run: PayrollRun;
  /** The chosen rows as they are now: after a refusal the list behind is read again and these follow it. */
  items: readonly RunPaymentItem[];
  nameOf: NameOf;
  /** What the server offers now (`RunPayments.methods`); left out, the form asks for it. */
  methods?: readonly PayoutMethod[];
  onClose: () => void;
  onSaved: (answer: RunPayments, count: number) => void;
  /** Reads the list again; a refusal, or a save without an answer. */
  onReread: () => Promise<unknown>;
  /** Another step for the same people ("pay it now" instead of later); left out, the dialog does not offer it. */
  onSwitch?: (step: PaymentStep) => void;
}

/**
 * One change for several people, all or nobody. Whoever is refused is named with what the list says now, and
 * the same form can then be sent for the others.
 */
export function usePaymentSave({ items, onSaved, onReread, onClose }: Pick<PaymentDialogProps, 'items' | 'onSaved' | 'onReread' | 'onClose'>) {
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [whole, setWhole] = useState<string | null>(null);
  const [refused, setRefused] = useState<ReadonlyMap<string, string>>(new Map());
  /** The last save got no answer: it may be stored. */
  const [unsure, setUnsure] = useState(false);
  /** One key per content: the same save sent again is stored once. */
  const key = useRef<{ key: string; content: string } | null>(null);
  const busy = useRef(false);

  function keyFor(content: unknown): string {
    const text = JSON.stringify(content);
    if (key.current?.content !== text) key.current = { key: newEntryKey(), content: text };
    return key.current.key;
  }

  async function save(sent: readonly RunPaymentItem[], send: () => Promise<ClientResult<RunPayments>>): Promise<CallOutcome<RunPayments> | null> {
    // A second press before the screen was drawn again.
    if (busy.current) return null;
    busy.current = true;
    setSaving(true);
    setFailure(null);
    setWhole(null);
    setRefused(new Map());
    const outcome = await callApi(send);
    if (outcome.ok) {
      onSaved(outcome.data, sent.length);
      return outcome;
    }
    const { details, code } = outcome.failure;
    const lost = ['NETWORK', 'INTERNAL', 'SERVICE_UNAVAILABLE'].includes(code);
    const people = refusedPeople(details, sent);
    const reason = wholeRefusal(details);
    // Who recorded it, and when, stands in the list, not in the refusal.
    if (people.size > 0 || reason) await onReread();
    busy.current = false;
    setSaving(false);
    setUnsure(lost);
    if (people.size > 0) setRefused(people);
    else if (reason) setWhole(reason);
    else if (Object.keys(payServerErrors(details)).length === 0) setFailure(outcome.failure);
    return outcome;
  }

  return {
    saving,
    failure,
    whole,
    refused: items.filter((item) => refused.has(item.payslip_id)).map((item) => ({ item, code: refused.get(item.payslip_id)! })),
    unsure,
    keyFor,
    save,
    close() {
      if (unsure) void onReread();
      onClose();
    },
  };
}

const NAMED: ReadonlySet<string> = new Set(['OWN_SALARY', 'NOTHING_TO_PAY', 'NOT_IN_RUN', 'DUPLICATE', 'RECEIPT_RECORDED', 'LOAN_REPAID', 'ALREADY_RECEIVED', 'SHEET_BEFORE_DENIAL', 'LEAVES_BEFORE']);

/** Why nothing was saved: person by person, with what is true now. */
export function Refusals({ save, nameOf }: { save: ReturnType<typeof usePaymentSave>; nameOf: NameOf }) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const who = useWho();
  const say = ({ item, code }: (typeof save.refused)[number]): ReactNode => {
    const name = nameOf(item);
    // The later salary as the list says it now; without a month it waits for a run that does not exist yet.
    if (code === 'CARRIED' || code === 'CARRY_FIXED') {
      const later = item.carried?.month;
      return later ? t(`payments.refused.${code}`, { name, month: monthLabel(later) }) : t(`payments.refused.${code}_NEXT`, { name });
    }
    if (code === 'ALREADY_PAID' && item.payment) {
      return t('payments.refused.ALREADY_PAID', {
        name,
        paid_on: dates.civil(item.payment.paid_on),
        by: who(item.payment.recorded_by),
        at: dates.instant(item.payment.recorded_at),
      });
    }
    if (code === 'RECEIVED_BY_EMPLOYEE' && item.receipt) return t('payments.refused.RECEIVED_BY_EMPLOYEE', { name, at: dates.instant(item.receipt.at) });
    if (code === 'SHEET_BEFORE_PAYMENT' && item.payment) return t('payments.refused.SHEET_BEFORE_PAYMENT', { name, date: dates.civil(item.payment.paid_on) });
    if (code === 'SHEET_BEFORE_DENIAL' && item.status === 'NOT_RECEIVED' && item.receipt) {
      return t('payments.refused.SHEET_BEFORE_DENIAL', { name, at: dates.instant(item.receipt.at) });
    }
    // Their words need nothing but the name.
    if (NAMED.has(code)) return t(`payments.refused.${code === 'SHEET_BEFORE_DENIAL' ? 'SHEET_BEFORE_OLD_DENIAL' : code}`, { name });
    return t('payments.refused.STALE', { name, status: t(`payments.status.${item.status}`) });
  };
  return (
    <>
      {save.whole ? (
        <InlineMessage tone="danger" role="alert">
          {t(save.whole, { max: MAX_PAYMENTS })}
        </InlineMessage>
      ) : null}
      {save.refused.length > 0 ? (
        <InlineMessage tone="danger" role="alert">
          <p className="font-semibold">{t('payments.refused.title')}</p>
          <ul className="list-disc ps-5">
            {save.refused.map((one) => (
              <li key={one.item.payslip_id}>{say(one)}</li>
            ))}
          </ul>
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

export function People({ items, nameOf }: { items: readonly RunPaymentItem[]; nameOf: NameOf }) {
  const { t } = usePayrollTranslation();
  if (items.length < 2) return null;
  return (
    <details className="text-sm">
      <summary className="cursor-pointer rounded-input py-2 font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring">{t('payments.names')}</summary>
      <ul className="max-h-40 overflow-y-auto">
        {items.map((item) => (
          <li key={item.payslip_id} className="flex justify-between gap-3 py-1">
            <span>{nameOf(item)}</span>
            <Sar halalas={item.amount} />
          </li>
        ))}
      </ul>
    </details>
  );
}

/** The month of the salary itself: a row of an earlier month on this page is not the month of the run. */
export function useTitle(key: PaymentStep, items: readonly RunPaymentItem[], nameOf: NameOf, month: string): string {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const months = [...new Set(items.map((item) => item.month).filter(Boolean))];
  const own = months.length === 1 ? monthLabel(months[0]!) : month;
  return items.length === 1 ? t(`payments.${key}.titleOne`, { name: nameOf(items[0]!), month: own }) : t(`payments.${key}.title`, { month: own });
}

/** How a salary may be paid now: the bank, and cash only with the recorded exemption. */
function useMethods(run: PayrollRun, given: readonly PayoutMethod[] | undefined): readonly PayoutMethod[] {
  const client = useApiClient();
  const [read, setRead] = useState<readonly PayoutMethod[]>(BANK_ONLY);
  useEffect(() => {
    if (given) return;
    let active = true;
    void callApi(() => payrollApi.payments(client, run.id)).then((outcome) => {
      if (active && outcome.ok) setRead(outcome.data.methods ?? BANK_ONLY);
    });
    return () => {
      active = false;
    };
  }, [client, run.id, given]);
  return given ?? read;
}

/** "I have paid these people": one date, one way, one number. Nothing is sent to a bank from here. */
export function RecordPaymentDialog({ run, items, nameOf, methods: given, onClose, onSaved, onReread }: PaymentDialogProps) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const dates = useDateFormatters();
  const month = useMonthLabel()(run.month);
  const title = useTitle('record', items, nameOf, month);
  const [values, setValues] = useState<PayValues>({ paid_on: today, method: 'BANK_TRANSFER', reference: '', method_reason: '', note: '' });
  const [errors, setErrors] = useState<PayErrors>({});
  const methods = useMethods(run, given);
  const maySettings = usePermissions().can(PERMISSION.settingsRead);
  const save = usePaymentSave({ items, onSaved, onReread, onClose });
  // Somebody refused is out by himself: his row says paid, or that nothing can be recorded.
  const payable = items.filter((item) => item.allowed_actions.includes('RECORD'));
  const tooMany = payable.length > MAX_PAYMENTS;
  const lockedOn = run.locked_at ? instantToCivilDate(run.locked_at) : null;

  function set(part: Partial<PayValues>) {
    setValues((prev) => ({ ...prev, ...part }));
    setErrors((prev) => ({ ...prev, ...Object.fromEntries(Object.keys(part).map((key) => [key, undefined])) }));
  }

  async function submit() {
    if (payable.length === 0 || tooMany) return false;
    const key = save.keyFor({ values, payable: payable.map((item) => [item.payslip_id, item.version]) });
    const checked = payBody(values, { items: payable, today, periodStart: run.period_start, key });
    setErrors(checked.errors);
    const { body } = checked;
    if (!body) return true;
    const outcome = await save.save(payable, () => payrollApi.recordPayments(client, run.id, body));
    if (!outcome || outcome.ok) return false;
    const wrong = payServerErrors(outcome.failure.details);
    setErrors(wrong);
    return Object.keys(wrong).length > 0;
  }

  const err = (field: keyof PayValues) => (errors[field] ? t(errors[field]) : undefined);
  return (
    <FormDialog
      title={title}
      description={
        <>
          {t('hs.count', { count: payable.length })} · <Sar halalas={sumOf(payable)} unit />
        </>
      }
      saving={save.saving}
      failure={save.failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={save.close}
      onSubmit={submit}
      submitLabel={
        save.refused.length > 0
          ? t('payments.record.rest', { n: payable.length, amount: formatSar(sumOf(payable)) })
          : t('payments.record.save', { amount: formatSar(sumOf(payable)) })
      }
      hideSubmit={payable.length === 0 || tooMany}
      stickyActions
    >
      <Refusals save={save} nameOf={nameOf} />
      {tooMany ? (
        <InlineMessage tone="danger" role="alert">
          {t('payments.refused.TOO_MANY', { max: MAX_PAYMENTS })}
        </InlineMessage>
      ) : null}
      <InlineMessage tone="info">{t('payments.recordOnly')}</InlineMessage>
      <People items={payable} nameOf={nameOf} />
      <Field
        label={t('payments.date')}
        required
        error={err('paid_on')}
        hint={lockedOn && values.paid_on && values.paid_on < lockedOn ? t('payments.beforeLock') : undefined}
      >
        {(control) => <Input {...control} type="date" max={today} value={values.paid_on} onChange={({ target }) => set({ paid_on: target.value })} />}
      </Field>
      <fieldset>
        <legend className="mb-1 text-sm font-medium">{t('payments.methodLabel')}</legend>
        <div className="flex flex-wrap gap-x-6">
          {methods.map((method) => (
            <label key={method} className="flex min-h-(--control-height) items-center gap-2 text-sm max-sm:min-h-11">
              <input type="radio" name="method" className="size-4 accent-primary" checked={values.method === method} onChange={() => { set({ method }); setErrors((prev) => ({ ...prev, reference: undefined, method_reason: undefined })); }} />
              {t(`payments.method.${method}`)}
            </label>
          ))}
        </div>
        {err('method') ? <p role="alert" className="text-xs font-medium text-danger-fg">{err('method')}</p> : null}
        {methods.includes('CASH') ? null : (
          <p className="text-xs text-muted-foreground">
            {t('payments.bankOnly')}{' '}
            {maySettings ? (
              <Link href="/admin/settings/payroll?focus=payroll.cash_exemption_reference" className="underline underline-offset-4">
                {t('payments.toExemption')}
              </Link>
            ) : null}
          </p>
        )}
      </fieldset>
      {values.method === 'BANK_TRANSFER' ? null : (
        <Field label={t('payments.why')} hint={t('payments.whyHint')} required error={err('method_reason')}>
          {(control) => <Input {...control} value={values.method_reason} onChange={({ target }) => set({ method_reason: target.value })} />}
        </Field>
      )}
      <Field
        label={t(`payments.reference.${values.method}`)}
        hint={payable.length > 1 && values.method === 'BANK_TRANSFER' ? t('payments.referenceHint') : undefined}
        required={values.method !== 'CASH'}
        error={err('reference')}
      >
        {(control) => <Input {...control} dir="ltr" value={values.reference} onChange={({ target }) => set({ reference: target.value })} />}
      </Field>
      <Field label={t('payments.note')} hint={t('payments.noteHint')} error={err('note')}>
        {(control) => <Input {...control} value={values.note} onChange={({ target }) => set({ note: target.value })} />}
      </Field>
      {values.paid_on ? <p className="text-sm text-muted-foreground">{t('payments.employeeSees', { month, date: dates.civil(values.paid_on) })}</p> : null}
    </FormDialog>
  );
}

/** Takes a wrong record back. The history keeps both steps, and no money comes back by it. */
export function UndoPaymentDialog({ run, items, nameOf, onClose, onSaved, onReread }: PaymentDialogProps) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const month = useMonthLabel()(run.month);
  const title = useTitle('undo', items, nameOf, month);
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string | undefined>();
  const save = usePaymentSave({ items, onSaved, onReread, onClose });
  const undoable = items.filter((item) => item.allowed_actions.includes('UNDO'));
  const tooMany = undoable.length > MAX_PAYMENTS;

  async function submit() {
    if (undoable.length === 0 || tooMany) return false;
    const problem = reasonProblem(reason);
    setError(problem);
    if (problem) return true;
    const key = save.keyFor({ reason, undoable: undoable.map((item) => [item.payslip_id, item.version]) });
    const outcome = await save.save(undoable, () => payrollApi.undoPayments(client, run.id, undoBody(undoable, reason, key)));
    return outcome?.ok === false && outcome.failure.details.some(({ field }) => field === 'reason');
  }

  return (
    <FormDialog
      title={title}
      description={
        <>
          {t('hs.count', { count: undoable.length })} · <Sar halalas={sumOf(undoable)} unit />
        </>
      }
      saving={save.saving}
      failure={save.failure}
      hasErrors={!!error}
      onClose={save.close}
      onSubmit={submit}
      submitLabel={t('payments.undo.save')}
      submitVariant="destructive"
      hideSubmit={undoable.length === 0 || tooMany}
    >
      <Refusals save={save} nameOf={nameOf} />
      {tooMany ? (
        <InlineMessage tone="danger" role="alert">
          {t('payments.refused.TOO_MANY', { max: MAX_PAYMENTS })}
        </InlineMessage>
      ) : null}
      <p className="text-sm">{t('payments.undo.text')}</p>
      <People items={undoable} nameOf={nameOf} />
      <Field label={t('payments.undo.reason')} hint={t('payments.undo.hint')} required error={error ? t(error) : undefined}>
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
