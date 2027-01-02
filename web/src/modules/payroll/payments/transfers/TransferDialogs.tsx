import { type ReactNode, useState } from 'react';
import { LoadingState } from '@/components/states';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { CheckboxField, FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { payrollApi } from '../../payrollApi';
import { formatSar } from '../../payrollModel';
import { Sar } from '../../payrollUi';
import { useTransfersTranslation } from './useTransfersTranslation';
import { reasonProblem } from '../paymentsModel';
import {
  type BlockPerson,
  MAX_IN_TRANSFER,
  type PaidErrors,
  type PaidValues,
  type PaymentWay,
  type Transfer,
  type TransferPaid,
  type TransferResult,
  amountOf,
  fieldErrors,
  paidBody,
  paidWithout,
} from './transfersModel';
import { AgainstInForm } from './Against';
import { RefusalsOfTransfer, TransferBadge, TransferRefusals, type TransferSave, usePersonName, useTransferSave } from './transfersUi';

interface SaveProps {
  onSaved: (result: TransferResult) => void;
  /** Reads what stands behind the form again: after a refusal, or a save without an answer. */
  onReread: () => Promise<unknown>;
  onClose: () => void;
}

const HowMany = ({ people, amount }: { people: number; amount: number }) => {
  const { t } = useTransfersTranslation();
  return (
    <>
      {t('hs.count', { count: people })} · <Sar halalas={amount} unit />
    </>
  );
};

/** "It was paid": one day, one reason and one number for all of them. */
function PaidForm({
  save,
  title,
  month,
  people,
  amount,
  blocked = false,
  waiting = false,
  refusals,
  send,
  children,
}: {
  save: TransferSave;
  title: string;
  /** Of the run, `YYYY-MM`. */
  month: string;
  people: number;
  amount: number;
  blocked?: boolean;
  /** Whom it pays is still being read: no sum is said and nothing can be saved. */
  waiting?: boolean;
  refusals: ReactNode;
  send: (paid: TransferPaid) => { call: () => Promise<ClientResult<TransferResult>>; sent?: readonly BlockPerson[] };
  children?: ReactNode;
}) {
  const { t } = useTransfersTranslation();
  const monthLabel = useMonthLabel();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const [values, setValues] = useState<PaidValues>({ paid_on: today, reason: '', reference: '' });
  const [errors, setErrors] = useState<PaidErrors>({});

  function set(part: Partial<PaidValues>) {
    setValues((prev) => ({ ...prev, ...part }));
    setErrors((prev) => ({ ...prev, ...Object.fromEntries(Object.keys(part).map((name) => [name, undefined])) }));
  }

  async function submit() {
    if (blocked || waiting) return false;
    const checked = paidBody(values, { today, monthStart: `${month}-01` });
    setErrors(checked.errors);
    if (!checked.paid) return true;
    const { call, sent } = send(checked.paid);
    const outcome = await save.save(call, sent);
    if (!outcome || outcome.ok) return false;
    const wrong = fieldErrors(outcome.failure.details);
    setErrors(wrong);
    return Object.keys(wrong).length > 0;
  }

  const err = (field: keyof PaidValues) => (errors[field] ? t(errors[field]) : undefined);
  return (
    <FormDialog
      title={title}
      description={waiting ? undefined : <HowMany people={people} amount={amount} />}
      saving={save.saving}
      failure={save.failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={save.close}
      onSubmit={submit}
      submitLabel={t('transfers.pay.save')}
      hideSubmit={blocked}
      submitDisabled={waiting}
      stickyActions
    >
      {refusals}
      {waiting ? <LoadingState lines={1} /> : null}
      {children}
      <InlineMessage tone="info">{t('payments.recordOnly')}</InlineMessage>
      <Field label={t('transfers.pay.day')} required error={err('paid_on')}>
        {(control) => <Input {...control} type="date" name="paid_on" min={`${month}-01`} max={today} value={values.paid_on} onChange={({ target }) => set({ paid_on: target.value })} />}
      </Field>
      <Field label={t('transfers.pay.reason')} hint={t('transfers.pay.reasonHint')} required error={err('reason')}>
        {(control) => <Input {...control} name="reason" value={values.reason} onChange={({ target }) => set({ reason: target.value })} />}
      </Field>
      <Field label={t('transfers.pay.reference')} hint={t('transfers.pay.referenceHint')} error={err('reference')}>
        {(control) => <Input {...control} name="reference" dir="ltr" value={values.reference} onChange={({ target }) => set({ reference: target.value })} />}
      </Field>
      {values.paid_on ? <p className="text-sm text-muted-foreground">{t('payments.employeeSees', { month: monthLabel(month), date: dates.civil(values.paid_on) })}</p> : null}
    </FormDialog>
  );
}

const targetsOf = (people: readonly BlockPerson[]) => people.map(({ payslip_id, version }) => ({ payslip_id, expected_version: version }));

/** Whom a new transfer takes: what is said of them, and whether that is too many for one save. */
function useNewTransfer(people: readonly BlockPerson[], props: SaveProps) {
  const { t } = useTransfersTranslation();
  const nameOf = usePersonName();
  const save = useTransferSave(props);
  const tooMany = people.length > MAX_IN_TRANSFER;
  // Of everybody the form was opened with: after a refusal the page is read again, and who was refused is no longer in it.
  const [names] = useState(() => new Map(people.map((person) => [person.employee.employee_id, nameOf(person)])));
  return {
    save,
    blocked: tooMany || people.length === 0,
    refusals: (
      <>
        <TransferRefusals save={save} names={names} />
        {tooMany ? (
          <InlineMessage tone="danger" role="alert">
            {t('transfers.refused.TOO_MANY', { max: MAX_IN_TRANSFER })}
          </InlineMessage>
        ) : null}
      </>
    ),
  };
}

type NewProps = SaveProps & { run: { id: string; month: string }; way: PaymentWay; people: readonly BlockPerson[] };

/** Marks people of a block paid at once: a transfer that is paid from the start. */
export function PayPeopleDialog({ run, way, people, ...props }: NewProps) {
  const { t } = useTransfersTranslation();
  const client = useApiClient();
  const { save, blocked, refusals } = useNewTransfer(people, props);
  return (
    <PaidForm
      save={save}
      title={t('transfers.pay.title', { way: t(`transfers.way.${way}`) })}
      month={run.month}
      people={people.length}
      amount={amountOf(people)}
      blocked={blocked}
      refusals={refusals}
      send={(paid) => {
        const content = { way, payslips: targetsOf(people), paid };
        const body = { ...content, idempotency_key: save.keyFor(content) };
        return { call: () => payrollApi.createTransfer(client, run.id, body), sent: people };
      }}
    >
      <AgainstInForm people={people} />
    </PaidForm>
  );
}

/** Marks a prepared transfer paid. */
export function PayTransferDialog({ transfer, ...props }: SaveProps & { transfer: Transfer }) {
  const { t } = useTransfersTranslation();
  const client = useApiClient();
  const save = useTransferSave(props);
  // Its run says who is in it, and which of them is the caller: his own salary is not recorded with it.
  const { state } = useApiLoad(() => payrollApi.paymentBlocks(client, transfer.run_id), [client, transfer.run_id, transfer.version]);
  const people = state.status === 'ready' ? state.data.blocks.flatMap((block) => block.people).filter((person) => person.transfer_id === transfer.id) : [];
  const pays = paidWithout(transfer, people);
  return (
    <PaidForm
      save={save}
      title={t('transfers.pay.titleOne', { number: transfer.number })}
      month={transfer.month}
      people={pays.people}
      amount={pays.amount}
      blocked={pays.onlyOwn}
      waiting={state.status === 'loading'}
      refusals={<RefusalsOfTransfer save={save} transferId={transfer.id} />}
      send={(paid) => ({ call: () => payrollApi.payTransfer(client, transfer.id, { expected_version: transfer.version, paid }) })}
    >
      {pays.own > 0 ? <InlineMessage tone="warning">{t('transfers.pay.own', { amount: formatSar(pays.ownAmount) })}</InlineMessage> : null}
      {state.status === 'failed' ? <InlineMessage tone="warning">{t('transfers.pay.peopleUnknown')}</InlineMessage> : null}
      {state.status === 'ready' ? <AgainstInForm people={people.filter((person) => !person.is_own)} /> : null}
    </PaidForm>
  );
}

function DayField({ value, error, onChange }: { value: string; error?: string; onChange: (day: string) => void }) {
  const { t } = useTransfersTranslation();
  return (
    <Field label={t('transfers.plannedOn')} hint={t('transfers.plannedOnHint')} error={error ? t(error) : undefined}>
      {(control) => <Input {...control} type="date" name="planned_on" value={value} onChange={({ target }) => onChange(target.value)} />}
    </Field>
  );
}

/** Holds the salaries of chosen people until they are paid. `forFile`: the bank file is made of it next. */
export function PrepareDialog({ run, way, people, forFile = false, ...props }: NewProps & { forFile?: boolean }) {
  const { t } = useTransfersTranslation();
  const client = useApiClient();
  const { save, blocked, refusals } = useNewTransfer(people, props);
  const [day, setDay] = useState('');
  const [error, setError] = useState<string>();

  async function submit() {
    if (blocked) return false;
    const content = { way, payslips: targetsOf(people), planned_on: day || null };
    const body = { ...content, idempotency_key: save.keyFor(content) };
    const outcome = await save.save(() => payrollApi.createTransfer(client, run.id, body), people);
    if (!outcome || outcome.ok) return false;
    const wrong = fieldErrors(outcome.failure.details).planned_on;
    setError(wrong);
    return !!wrong;
  }

  return (
    <FormDialog
      title={t('transfers.prepare.title', { way: t(`transfers.way.${way}`) })}
      description={<HowMany people={people.length} amount={amountOf(people)} />}
      saving={save.saving}
      failure={save.failure}
      hasErrors={!!error}
      onClose={save.close}
      onSubmit={submit}
      submitLabel={t(forFile ? 'transfers.prepare.saveForFile' : 'transfers.prepare.save')}
      hideSubmit={blocked}
    >
      {refusals}
      <p className="text-sm">{t('transfers.prepare.text')}</p>
      <AgainstInForm people={people} />
      {forFile ? <p className="text-sm">{t('transfers.prepare.forFile')}</p> : null}
      <DayField value={day} error={error} onChange={(next) => { setDay(next); setError(undefined); }} />
    </FormDialog>
  );
}

/** Another planned day for a prepared transfer, or none. */
export function TransferDayDialog({ transfer, ...props }: SaveProps & { transfer: Transfer }) {
  const { t } = useTransfersTranslation();
  const client = useApiClient();
  const save = useTransferSave(props);
  const [day, setDay] = useState(transfer.planned_on ?? '');
  const [error, setError] = useState<string>();

  async function submit() {
    const outcome = await save.save(() => payrollApi.changeTransferDay(client, transfer.id, { expected_version: transfer.version, planned_on: day || null }));
    if (!outcome || outcome.ok) return false;
    const wrong = fieldErrors(outcome.failure.details).planned_on;
    setError(wrong);
    return !!wrong;
  }

  return (
    <FormDialog
      title={t('transfers.day.title', { number: transfer.number })}
      description={<HowMany people={transfer.people} amount={transfer.amount} />}
      saving={save.saving}
      failure={save.failure}
      hasErrors={!!error}
      onClose={save.close}
      onSubmit={submit}
      submitLabel={t('transfers.day.save')}
      submitDisabled={day === (transfer.planned_on ?? '')}
    >
      <RefusalsOfTransfer save={save} transferId={transfer.id} />
      <DayField value={day} error={error} onChange={(next) => { setDay(next); setError(undefined); }} />
    </FormDialog>
  );
}

/** One of several transfers of a block. */
export function TransferChoice({ transfers, value, onChange, legend }: { transfers: readonly Transfer[]; value: string; onChange: (id: string) => void; legend: string }) {
  const { t } = useTransfersTranslation();
  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="mb-1 text-sm font-medium">{legend}</legend>
      {transfers.map((one) => (
        <label key={one.id} className="flex min-h-11 items-center gap-3 rounded-input border border-border px-3 py-2 text-sm">
          <input type="radio" name="transfer" className="size-4 accent-primary" checked={value === one.id} onChange={() => onChange(one.id)} />
          <span className="min-w-0 flex-1">
            {t('transfers.number', { number: one.number })} · <HowMany people={one.people} amount={one.amount} />
          </span>
          <TransferBadge state={one.state} />
        </label>
      ))}
    </fieldset>
  );
}

/** All its salaries are to be paid again. It brings no money back. */
export function CancelTransferDialog({ transfers, ...props }: SaveProps & { transfers: readonly Transfer[] }) {
  const { t } = useTransfersTranslation();
  const client = useApiClient();
  const save = useTransferSave(props);
  const [chosen, setChosen] = useState(transfers.length === 1 ? transfers[0]!.id : '');
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string>();
  const [asked, setAsked] = useState(false);
  const [knowsFile, setKnowsFile] = useState(false);
  const dates = useDateFormatters();
  const transfer = transfers.find(({ id }) => id === chosen);
  // The bank may have the file of a transfer that waits: cancelled here, it is paid there all the same.
  const fileAt = transfer?.state === 'PREPARED' ? transfer.file_exported_at : null;

  async function submit() {
    setAsked(true);
    const problem = reasonProblem(reason);
    setError(problem);
    if (problem || !transfer || (fileAt && !knowsFile)) return true;
    const outcome = await save.save(() => payrollApi.cancelTransfer(client, transfer.id, { expected_version: transfer.version, reason: reason.trim(), ...(fileAt ? { acknowledge_bank_file: true } : {}) }));
    if (!outcome || outcome.ok) return false;
    const wrong = fieldErrors(outcome.failure.details).reason;
    setError(wrong);
    return !!wrong;
  }

  return (
    <FormDialog
      title={transfer ? t('transfers.cancel.titleOne', { number: transfer.number }) : t('transfers.cancel.title')}
      description={transfer ? <HowMany people={transfer.people} amount={transfer.amount} /> : undefined}
      saving={save.saving}
      failure={save.failure}
      hasErrors={!!error || (asked && (!transfer || (!!fileAt && !knowsFile)))}
      onClose={save.close}
      onSubmit={submit}
      submitLabel={t('transfers.cancel.save')}
      submitVariant="destructive"
      dismissLabel={t('transfers.cancel.keep')}
    >
      {transfer ? <RefusalsOfTransfer save={save} transferId={transfer.id} /> : null}
      {transfers.length > 1 ? <TransferChoice transfers={transfers} value={chosen} onChange={(id) => { setChosen(id); setKnowsFile(false); setAsked(false); }} legend={t('transfers.cancel.which')} /> : null}
      {asked && !transfer ? <p role="alert" className="text-xs font-medium text-danger-fg">{t('transfers.cancel.whichError')}</p> : null}
      <p className="text-sm">{t(transfer?.state === 'PREPARED' ? 'transfers.cancel.textPrepared' : 'transfers.cancel.text')}</p>
      {fileAt ? (
        <div className="flex flex-col gap-2">
          <InlineMessage tone="warning">{t('transfers.cancel.fileMade', { at: dates.instant(fileAt) })}</InlineMessage>
          <CheckboxField name="acknowledge_bank_file" label={t('transfers.cancel.acknowledge')} checked={knowsFile} onChange={setKnowsFile} />
          {asked && !knowsFile ? <p role="alert" className="text-xs font-medium text-danger-fg">{t('transfers.cancel.tick')}</p> : null}
        </div>
      ) : null}
      <Field label={t('transfers.cancel.reason')} hint={t('payments.undo.hint')} required error={error ? t(error) : undefined}>
        {(control) => <Input {...control} name="reason" value={reason} onChange={({ target }) => { setReason(target.value); setError(undefined); }} />}
      </Field>
    </FormDialog>
  );
}
