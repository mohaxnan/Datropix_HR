import { type ReactNode, useState } from 'react';
import { Link } from '@/app/router';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useMonthLabel } from '@/modules/time/timeUi';
import { CustodyForm, type OnClose, textareaClasses, useSave } from './CustodyForm';
import { custodyApi } from './custodyApi';
import type { Assignment, DamageCase } from './custodyTypes';
import { Money } from './custodyUi';
import {
  type AnswerValues,
  DAMAGE_CHOICES,
  DAMAGE_TEXT_MAX,
  type DamageFactsValues,
  type DecisionValues,
  OBJECTION_OUTCOMES,
  type PaymentValues,
  REFERENCE_MAX,
  TOLD_WAYS,
  type ToldValues,
  factsOf,
  validateAnswer,
  validateDecision,
  validateFacts,
  validateObjection,
  validatePayment,
  validateTold,
  validateWaiver,
} from './damageModel';
import { useCustodyTranslation } from './useCustodyTranslation';

// Every step of a damage case. Each dialog says what will happen before anything is sent.

interface CaseDialogProps {
  item: DamageCase;
  onClose: OnClose;
  onSaved: (item: DamageCase) => void;
}

/** What the step will do, and when. */
function Effects({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="rounded-card border border-info-border bg-info-bg p-3 text-sm text-info-fg" aria-live="polite">
      <h3 className="mb-1 font-semibold">{title}</h3>
      <ul className="flex list-disc flex-col gap-1 ps-5">{children}</ul>
    </section>
  );
}

function TextField({
  name,
  label,
  hint,
  value,
  error,
  rows = 3,
  onChange,
}: {
  name: string;
  label: string;
  hint?: string;
  value: string;
  error?: string;
  rows?: number;
  onChange: (value: string) => void;
}) {
  return (
    <Field label={label} hint={hint} required error={error}>
      {(control) => (
        <textarea {...control} name={name} rows={rows} maxLength={DAMAGE_TEXT_MAX} className={textareaClasses} value={value} onChange={(event) => onChange(event.target.value)} />
      )}
    </Field>
  );
}

function AmountField({ name, label, hint, value, error, onChange }: { name: string; label: string; hint?: ReactNode; value: string; error?: string; onChange: (value: string) => void }) {
  return (
    <Field label={label} hint={hint} required error={error}>
      {(control) => <Input {...control} name={name} inputMode="decimal" dir="ltr" className="max-w-48" value={value} onChange={(event) => onChange(event.target.value)} />}
    </Field>
  );
}

function Choices<K extends string>({
  name,
  legend,
  options,
  value,
  error,
  onChange,
}: {
  name: string;
  legend: string;
  options: ReadonlyArray<{ key: K; label: string }>;
  value: K | '';
  error?: string;
  onChange: (key: K) => void;
}) {
  return (
    <fieldset className="flex flex-col gap-1">
      <legend className="mb-1 text-sm font-medium">
        {legend}
        <span aria-hidden="true" className="text-danger-fg">
          {' '}*
        </span>
      </legend>
      {options.map((option) => (
        <label key={option.key} className="flex min-h-(--control-height) items-center gap-2 text-sm">
          <input
            type="radio"
            name={name}
            className="size-4 accent-primary"
            aria-invalid={error ? true : undefined}
            checked={value === option.key}
            onChange={() => onChange(option.key)}
          />
          {option.label}
        </label>
      ))}
      {error ? <p className="text-xs font-medium text-danger-fg">{error}</p> : null}
    </fieldset>
  );
}

/** Who decided cannot answer: a company with one such person reads what to do about it. */
export function SecondPersonNote() {
  const { t } = useCustodyTranslation();
  const { can } = usePermissions();
  return (
    <>
      {t('damage.secondPerson')}{' '}
      {can(PERMISSION.roleRead) ? (
        <Link href="/admin/roles" className="underline underline-offset-4">
          {t('damage.toRoles')}
        </Link>
      ) : null}
    </>
  );
}

function FactsFields({
  values,
  errors,
  bookValue,
  onChange,
}: {
  values: DamageFactsValues;
  errors: Partial<Record<keyof DamageFactsValues, string>>;
  bookValue?: number | null;
  onChange: (values: DamageFactsValues) => void;
}) {
  const { t } = useCustodyTranslation();
  const err = (key: keyof DamageFactsValues) => (errors[key] ? t(errors[key]!) : undefined);
  return (
    <>
      <TextField
        name="description"
        label={t('damage.create.description')}
        hint={t('damage.create.descriptionHint')}
        rows={4}
        value={values.description}
        error={err('description')}
        onChange={(description) => onChange({ ...values, description })}
      />
      <AmountField
        name="estimated_cost"
        label={t('damage.create.cost')}
        value={values.estimated_cost}
        error={err('estimated_cost')}
        hint={
          <>
            {t('damage.create.costHint')}
            {bookValue ? (
              <>
                {' '}
                {t('return.bookValue')}: <Money halalas={bookValue} unit />
              </>
            ) : null}
          </>
        }
        onChange={(estimated_cost) => onChange({ ...values, estimated_cost })}
      />
    </>
  );
}

/** A case for a returned item: what happened and what it costs. Nothing is decided or asked for by this. */
export function OpenCaseDialog({ assignment, onClose, onSaved }: { assignment: Assignment; onClose: OnClose; onSaved: (item: DamageCase) => void }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const [values, setValues] = useState(() => factsOf(null));
  const form = useSave<DamageFactsValues>();
  const missing = assignment.accessories_missing ?? [];

  async function submit() {
    const { errors, body } = validateFacts(values);
    form.setErrors(errors);
    if (!body) return true;
    return form.save(() => callApi(() => custodyApi.openDamageCase(client, { assignment_id: assignment.id, ...body })), onSaved);
  }

  return (
    <CustodyForm
      state={form}
      title={t('damage.create.title', { name: assignment.asset_name })}
      description={assignment.condition_in ? t('damage.create.returnedAs', { condition: t(`condition.${assignment.condition_in}`) }) : undefined}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('damage.create.submit')}
    >
      {missing.length > 0 ? (
        <p className="text-sm wrap-anywhere">
          {t('assignment.missing')}: {missing.join(t('common.comma'))}
        </p>
      ) : null}
      <FactsFields values={values} errors={form.errors} bookValue={assignment.value} onChange={setValues} />
      <Effects title={t('damage.effect.title')}>
        <li>{t('damage.create.effectNothing')}</li>
        <li>{t('damage.create.effectReads')}</li>
      </Effects>
    </CustodyForm>
  );
}

/** Until the decision the description and the cost can be put right. */
export function CorrectCaseDialog({ item, onClose, onSaved }: CaseDialogProps) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const [values, setValues] = useState(() => factsOf(item));
  const form = useSave<DamageFactsValues>();

  async function submit() {
    const { errors, body } = validateFacts(values);
    form.setErrors(errors);
    if (!body) return true;
    return form.save(() => callApi(() => custodyApi.updateDamageCase(client, item.id, body)), onSaved);
  }

  return (
    <CustodyForm state={form} title={t('damage.correct.title')} description={t('damage.correct.hint')} onClose={onClose} onSubmit={submit} submitLabel={t('damage.correct.submit')}>
      <FactsFields values={values} errors={form.errors} onChange={setValues} />
    </CustodyForm>
  );
}

/** From the salary, paid directly, or nothing: with what each one sets going, before it is sent. */
export function DecideDialog({ item, onClose, onSaved }: CaseDialogProps) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const [values, setValues] = useState<DecisionValues>({ choice: '', amount: '', reason: '' });
  const form = useSave<DecisionValues>();
  const err = (key: keyof DecisionValues) => (form.errors[key] ? t(form.errors[key]!) : undefined);
  const { can } = usePermissions();
  const charges = values.choice === 'PAYROLL' || values.choice === 'DIRECT';

  async function submit() {
    const { errors, body } = validateDecision(values, item.estimated_cost);
    form.setErrors(errors);
    if (!body) return true;
    return form.save(
      () => callApi(() => custodyApi.decideDamageCase(client, item.id, body)),
      onSaved,
      (field) => (field === 'charge_amount' ? 'amount' : field === 'recovery' || field === 'outcome' ? 'choice' : (field as keyof DecisionValues)),
    );
  }

  return (
    <CustodyForm
      state={form}
      title={t('damage.decide.title', { name: item.asset_name })}
      description={t('damage.decide.hint')}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('damage.decide.submit')}
    >
      <Choices
        name="choice"
        legend={t('damage.decide.what')}
        options={DAMAGE_CHOICES.map((key) => ({ key, label: t(`damage.choice.${key}`) }))}
        value={values.choice}
        error={err('choice')}
        onChange={(choice) => setValues({ ...values, choice })}
      />
      {charges ? (
        <AmountField
          name="amount"
          label={t('damage.decide.amount')}
          value={values.amount}
          error={err('amount')}
          hint={
            <>
              {t('damage.decide.atMost')} <Money halalas={item.estimated_cost} unit />
            </>
          }
          onChange={(amount) => setValues({ ...values, amount })}
        />
      ) : null}
      <TextField
        name="reason"
        label={t('damage.decide.reason')}
        hint={t('damage.employeeReads')}
        value={values.reason}
        error={err('reason')}
        onChange={(reason) => setValues({ ...values, reason })}
      />
      {values.choice ? (
        <Effects title={t('damage.effect.title')}>
          {charges ? (
            <>
              <li>{t('damage.effect.told')}</li>
              <li>
                {t('damage.effect.period')}{' '}
                {can(PERMISSION.settingsRead) ? (
                  <Link href="/admin/settings/discipline" className="underline underline-offset-4">
                    {t('damage.toSettings')}
                  </Link>
                ) : null}
              </li>
              <li>{t(`damage.effect.${values.choice === 'PAYROLL' ? 'payrollStart' : 'direct'}`)}</li>
              {values.choice === 'PAYROLL' ? <li>{t('damage.effect.payrollCap')}</li> : null}
              <li>
                <SecondPersonNote />
              </li>
            </>
          ) : (
            <li>{t('damage.effect.noCharge')}</li>
          )}
          <li>{t('damage.effect.final')}</li>
        </Effects>
      ) : null}
    </CustodyForm>
  );
}

/** He has no account, or does not open the case: HR told him outside the system. His time to object starts that day. */
export function TellDialog({ item, onClose, onSaved }: CaseDialogProps) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  // No day is filled in: a last day hangs on it, and it cannot be changed afterwards.
  const [values, setValues] = useState<ToldValues>({ told_on: '', told_via: '' });
  const form = useSave<ToldValues>();
  const err = (key: keyof ToldValues) => (form.errors[key] ? t(form.errors[key]!) : undefined);

  async function submit() {
    const { errors, body } = validateTold(values, today);
    form.setErrors(errors);
    if (!body) return true;
    return form.save(() => callApi(() => custodyApi.recordTold(client, item.id, body)), onSaved);
  }

  return (
    <CustodyForm state={form} title={t('damage.tell.title')} description={t('damage.tell.hint')} onClose={onClose} onSubmit={submit} submitLabel={t('damage.tell.submit')}>
      <Choices
        name="told_via"
        legend={t('damage.tell.how')}
        options={TOLD_WAYS.map((key) => ({ key, label: t(`damage.via.${key}`) }))}
        value={values.told_via}
        error={err('told_via')}
        onChange={(told_via) => setValues({ ...values, told_via })}
      />
      <Field label={t('damage.tell.on')} hint={t('damage.tell.onHint')} required error={err('told_on')}>
        {(control) => <Input {...control} type="date" name="told_on" max={today} value={values.told_on} onChange={(event) => setValues({ ...values, told_on: event.target.value })} />}
      </Field>
      <Effects title={t('damage.effect.title')}>
        <li>{t('damage.tell.effectStart')}</li>
        <li>{t('damage.tell.effectAccount')}</li>
        <li>{t('damage.tell.effectOnce')}</li>
      </Effects>
    </CustodyForm>
  );
}

/** The employee's own words, once. */
export function ObjectDialog({ item, onClose, onSaved }: CaseDialogProps) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const [text, setText] = useState('');
  const form = useSave<{ text: string }>();

  async function submit() {
    const { errors, body } = validateObjection(text);
    form.setErrors(errors);
    if (!body) return true;
    return form.save(() => callApi(() => custodyApi.objectToCharge(client, item.id, body)), onSaved);
  }

  return (
    <CustodyForm
      state={form}
      title={t('damage.object.title')}
      description={item.objection_deadline ? t('damage.object.until', { date: dates.civil(item.objection_deadline) }) : undefined}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('damage.object.submit')}
    >
      <TextField
        name="text"
        label={t('damage.object.text')}
        hint={t('damage.object.textHint')}
        rows={5}
        value={text}
        error={form.errors.text ? t(form.errors.text) : undefined}
        onChange={setText}
      />
      <Effects title={t('damage.effect.title')}>
        <li>{t('damage.object.effectWho')}</li>
        <li>{t('damage.object.effectHold')}</li>
        <li>{t('damage.object.effectOnce')}</li>
      </Effects>
    </CustodyForm>
  );
}

/** He takes his objection back: the amount stands. */
export function TakeBackDialog({ item, onClose, onSaved }: CaseDialogProps) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const form = useSave<Record<string, never>>();
  return (
    <CustodyForm
      state={form}
      title={t('damage.takeBack.title')}
      description={t('damage.takeBack.hint')}
      onClose={onClose}
      onSubmit={() => form.save(() => callApi(() => custodyApi.withdrawObjection(client, item.id)), onSaved, () => undefined)}
      submitLabel={t('damage.takeBack.submit')}
      submitVariant="destructive"
      dismissLabel={t('damage.takeBack.keep')}
    />
  );
}

/** Somebody else than the decider answers: no amount, a lower one, or the same. */
export function AnswerDialog({ item, onClose, onSaved }: CaseDialogProps) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const today = useTodayCivilDate();
  const due = item.due_amount ?? 0;
  const [values, setValues] = useState<AnswerValues>({ outcome: '', amount: '', reason: '' });
  const form = useSave<AnswerValues>();
  const err = (key: keyof AnswerValues) => (form.errors[key] ? t(form.errors[key]!) : undefined);

  async function submit() {
    const { errors, body } = validateAnswer(values, due);
    form.setErrors(errors);
    if (!body) return true;
    return form.save(() => callApi(() => custodyApi.answerObjection(client, item.id, body)), onSaved);
  }

  return (
    <CustodyForm state={form} title={t('damage.answer.title')} onClose={onClose} onSubmit={submit} submitLabel={t('damage.answer.submit')}>
      <div className="rounded-card bg-muted p-3 text-sm">
        <h3 className="mb-1 text-xs font-medium text-muted-foreground">{t('damage.objection.said')}</h3>
        <p className="whitespace-pre-line wrap-anywhere">{item.objection?.text}</p>
      </div>
      <Choices
        name="outcome"
        legend={t('damage.answer.what')}
        options={OBJECTION_OUTCOMES.map((key) => ({ key, label: t(`damage.answer.outcome.${key}`) }))}
        value={values.outcome}
        error={err('outcome')}
        onChange={(outcome) => setValues({ ...values, outcome })}
      />
      {values.outcome === 'REDUCED' ? (
        <AmountField
          name="amount"
          label={t('damage.answer.amount')}
          value={values.amount}
          error={err('amount')}
          hint={
            <>
              {t('damage.answer.below')} <Money halalas={due} unit />
            </>
          }
          onChange={(amount) => setValues({ ...values, amount })}
        />
      ) : null}
      <TextField
        name="reason"
        label={t('damage.answer.reason')}
        hint={t('damage.employeeReads')}
        value={values.reason}
        error={err('reason')}
        onChange={(reason) => setValues({ ...values, reason })}
      />
      {values.outcome ? (
        <Effects title={t('damage.effect.title')}>
          <li>{t('damage.answer.effectTold')}</li>
          {values.outcome === 'ACCEPTED' ? (
            <li>{t('damage.answer.effectClosed')}</li>
          ) : item.recovery === 'PAYROLL' ? (
            <>
              <li>{t('damage.answer.effectPayroll', { month: monthLabel(today.slice(0, 7)) })}</li>
              <li>{t('damage.effect.payrollCap')}</li>
            </>
          ) : (
            <li>{t('damage.effect.direct')}</li>
          )}
        </Effects>
      ) : null}
    </CustodyForm>
  );
}

/** A run that is not locked holds a part: it must be calculated again after the case is closed. */
function HeldNote({ item }: { item: DamageCase }) {
  const { t } = useCustodyTranslation();
  if (item.in_payroll <= 0) return null;
  return (
    <InlineMessage tone="warning">
      {t('damage.held')} <Money halalas={item.in_payroll} unit />
    </InlineMessage>
  );
}

function Remaining({ item }: { item: DamageCase }) {
  const { t } = useCustodyTranslation();
  return (
    <p className="text-sm font-medium">
      {t('damage.money.remaining')}: <Money halalas={item.remaining} unit />
    </p>
  );
}

/** HR asks for nothing more of what is left. */
export function WaiveDialog({ item, onClose, onSaved }: CaseDialogProps) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const [reason, setReason] = useState('');
  const form = useSave<{ reason: string }>();

  async function submit() {
    const { errors, body } = validateWaiver(reason);
    form.setErrors(errors);
    if (!body) return true;
    return form.save(() => callApi(() => custodyApi.waiveCharge(client, item.id, body)), onSaved);
  }

  return (
    <CustodyForm state={form} title={t('damage.waive.title')} description={t('damage.waive.hint')} onClose={onClose} onSubmit={submit} submitLabel={t('damage.waive.submit')}>
      <Remaining item={item} />
      <TextField
        name="reason"
        label={t('damage.waive.reason')}
        hint={t('damage.employeeReads')}
        value={reason}
        error={form.errors.reason ? t(form.errors.reason) : undefined}
        onChange={setReason}
      />
      <HeldNote item={item} />
    </CustodyForm>
  );
}

/** The employee paid the whole rest outside payroll: recorded here, no money moves. */
export function PaymentDialog({ item, onClose, onSaved }: CaseDialogProps) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const [values, setValues] = useState<PaymentValues>({ paid_on: today, reference: '' });
  const form = useSave<PaymentValues>();
  const err = (key: keyof PaymentValues) => (form.errors[key] ? t(form.errors[key]!) : undefined);

  async function submit() {
    const { errors, body } = validatePayment(values, { remaining: item.remaining, today });
    form.setErrors(errors);
    if (!body) return true;
    return form.save(() => callApi(() => custodyApi.recordPayment(client, item.id, body)), onSaved);
  }

  return (
    <CustodyForm state={form} title={t('damage.pay.title')} description={t('damage.pay.hint')} onClose={onClose} onSubmit={submit} submitLabel={t('damage.pay.submit')}>
      <Remaining item={item} />
      <Field label={t('damage.pay.on')} required error={err('paid_on')}>
        {(control) => <Input {...control} type="date" name="paid_on" max={today} value={values.paid_on} onChange={(event) => setValues({ ...values, paid_on: event.target.value })} />}
      </Field>
      <Field label={t('damage.pay.reference')} hint={t('damage.pay.referenceHint')} error={err('reference')}>
        {(control) => <Input {...control} name="reference" maxLength={REFERENCE_MAX} value={values.reference} onChange={(event) => setValues({ ...values, reference: event.target.value })} />}
      </Field>
      <HeldNote item={item} />
    </CustodyForm>
  );
}
