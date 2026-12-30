import type { Schemas } from '@datropix/api-client';
import { useState } from 'react';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, type ClientResult, useApiLoad } from '@/lib/apiResult';
import { readUnits } from '@/lib/numbers';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { sarInputValue } from '@/modules/payroll/payrollModel';
import { useMonthLabel } from '@/modules/time/timeUi';

type GosiRate = Schemas['GosiRate'];
type GosiRateInput = Schemas['GosiRateInput'];

const REGIMES = ['SAUDI_LEGACY', 'SAUDI_NEW', 'NON_SAUDI'] as const satisfies ReadonlyArray<GosiRate['regime']>;
/** Hundredths of a percent, as the server keeps them (contract `GosiRateInput`). */
const FULL = 10_000;
const NOTE_MAX = 500;

interface Values {
  regime: GosiRate['regime'] | '';
  effective_from: string;
  employee_rate_bp: string;
  employer_rate_bp: string;
  min_wage: string;
  max_wage: string;
  note: string;
}
type Errors = Partial<Record<keyof Values, string>>;

const EMPTY: Values = { regime: '', effective_from: '', employee_rate_bp: '', employer_rate_bp: '', min_wage: '', max_wage: '', note: '' };

type LockedRun = Pick<Schemas['PayrollRun'], 'month' | 'period_end'>;

/** The latest month whose locked run the version would reach, were it not locked: from its date until the next version of the scheme. */
export function lockedMonth(runs: readonly LockedRun[], rates: readonly GosiRate[], { regime, effective_from: from }: Pick<Values, 'regime' | 'effective_from'>): string | null {
  if (!regime || !from) return null;
  const next = rates.filter((rate) => rate.regime === regime && rate.effective_from > from).map((rate) => rate.effective_from).sort()[0];
  const reached = runs.filter(({ period_end: end }) => end >= from && (!next || end < next)).map(({ month }) => month);
  return reached.sort().at(-1) ?? null;
}

/** The figures of the version: the note may differ. */
const FIGURES = ['regime', 'effective_from', 'employee_rate_bp', 'employer_rate_bp', 'min_wage', 'max_wage'] as const;

/** The typed version, or what is wrong with it (keys under `hub.gosi.add.error`). The limits are those of the server. */
export function readGosiRate(values: Values): { input: GosiRateInput | null; errors: Errors } {
  const errors: Errors = {};
  const share = (key: 'employee_rate_bp' | 'employer_rate_bp') => {
    const value = readUnits(values[key], { decimals: 2, digits: 3 });
    if (value === null || value > FULL) errors[key] = 'share';
    return value ?? 0;
  };
  const wage = (key: 'min_wage' | 'max_wage') => {
    const value = readUnits(values[key], { decimals: 2, digits: 8, money: true });
    if (value === null || (key === 'max_wage' && value === 0)) errors[key] = 'amount';
    return value ?? 0;
  };
  if (!values.regime) errors.regime = 'required';
  if (!/^\d{4}-\d{2}-\d{2}$/.test(values.effective_from)) errors.effective_from = 'required';
  const input = {
    regime: values.regime || 'SAUDI_LEGACY',
    effective_from: values.effective_from,
    employee_rate_bp: share('employee_rate_bp'),
    employer_rate_bp: share('employer_rate_bp'),
    min_wage: wage('min_wage'),
    max_wage: wage('max_wage'),
    note: values.note.trim() || null,
  };
  if (!errors.min_wage && !errors.max_wage && input.min_wage > input.max_wage) errors.min_wage = 'order';
  if ([...(input.note ?? '')].length > NOTE_MAX) errors.note = 'note';
  return { input: Object.keys(errors).length > 0 ? null : input, errors };
}

/**
 * A new version of the insurance rates of one scheme (`POST /v1/payroll/gosi-rates`). Versions are never changed or deleted,
 * so the form says so first. There is one version per scheme and date: after a lost answer the list tells whether it is there.
 */
export function GosiRateDialog({
  rates,
  today,
  onClose,
  onFresh,
  onSaved,
}: {
  rates: readonly GosiRate[];
  today: string;
  onClose: () => void;
  /** The list of now, when nothing was saved. */
  onFresh: (rates: GosiRate[]) => void;
  onSaved: (rates: GosiRate[] | null, saved: GosiRateInput) => void;
}) {
  const { t } = useAdminTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const monthLabel = useMonthLabel();
  // Who may read the runs is told of the locked months; for the others, and when they cannot be read, the text above says the rule.
  const mayReadRuns = can(PERMISSION.payrollRunRead);
  const { state: runs } = useApiLoad(
    async (): Promise<ClientResult<{ items: LockedRun[] }>> =>
      mayReadRuns ? client.GET('/v1/payroll/runs', { params: { query: { status: 'LOCKED', limit: 200 } } }) : { data: { items: [] }, response: new Response() },
    [client, mayReadRuns],
  );
  const [values, setValues] = useState<Values>(EMPTY);
  const [errors, setErrors] = useState<Errors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<'notSaved' | 'unknown' | null>(null);

  function set(change: Partial<Values>) {
    setValues((now) => ({ ...now, ...change }));
    setErrors((now) => Object.fromEntries(Object.entries(now).filter(([key]) => !(key in change))));
    setFailure(null);
    setNotice(null);
  }

  /** The figures of the scheme that hold today are the start: most new versions change one of them. */
  function choose(regime: Values['regime']) {
    const now = rates.filter((rate) => rate.regime === regime && rate.effective_from <= today).sort((a, b) => b.effective_from.localeCompare(a.effective_from))[0];
    set({
      regime,
      employee_rate_bp: now ? String(now.employee_rate_bp / 100) : '',
      employer_rate_bp: now ? String(now.employer_rate_bp / 100) : '',
      min_wage: now ? sarInputValue(now.min_wage) : '',
      max_wage: now ? sarInputValue(now.max_wage) : '',
    });
  }

  async function submit(): Promise<boolean> {
    const { input, errors: wrong } = readGosiRate(values);
    setErrors(wrong);
    setFailure(null);
    setNotice(null);
    if (!input) return true;
    setSaving(true);
    const sent = await callApi(() => client.POST('/v1/payroll/gosi-rates', { body: input }));
    const list = await callApi(() => client.GET('/v1/payroll/gosi-rates'));
    setSaving(false);
    if (sent.ok) {
      onSaved(list.ok ? list.data.items : null, input);
      return false;
    }
    const lost = ['NETWORK', 'INTERNAL', 'SERVICE_UNAVAILABLE'].includes(sent.failure.code);
    const duplicate = sent.failure.details.some(({ code }) => code === 'DUPLICATE');
    // "There is one from that date" can be the reader's own, which arrived after an answer that was lost.
    if ((lost || duplicate) && list.ok && list.data.items.some((rate) => FIGURES.every((key) => rate[key] === input[key]))) {
      onSaved(list.data.items, input);
      return false;
    }
    if (list.ok) onFresh(list.data.items);
    if (lost) {
      setNotice(list.ok ? 'notSaved' : 'unknown');
      return false;
    }
    const refused: Errors = {};
    for (const { field, code } of sent.failure.details) {
      if (field in EMPTY) refused[field as keyof Values] = code === 'DUPLICATE' ? (list.ok ? 'duplicate' : 'duplicateUnread') : 'refused';
    }
    setErrors(refused);
    setFailure(sent.failure);
    return Object.keys(refused).length > 0;
  }

  const locked = runs.status === 'ready' ? lockedMonth(runs.data.items, rates, values) : null;
  const error = (key: keyof Values) => (errors[key] ? t(`hub.gosi.add.error.${errors[key]}`) : undefined);
  const text = (key: Exclude<keyof Values, 'regime'>, label: string, more: { type?: string; inputMode?: 'decimal'; required?: boolean } = {}) => (
    <Field label={label} error={error(key)} required={more.required ?? true}>
      {(control) => <Input {...control} name={key} type={more.type} inputMode={more.inputMode} value={values[key]} disabled={saving} onChange={({ target }) => set({ [key]: target.value })} />}
    </Field>
  );

  return (
    <FormDialog title={t('hub.gosi.add.title')} description={t('hub.gosi.add.about')} saving={saving} failure={failure} hasErrors={Object.keys(errors).length > 0} onClose={onClose} onSubmit={submit} submitLabel={t('hub.gosi.add.save')}>
      {notice ? (
        <InlineMessage tone="warning" role="alert">
          {t(`hub.gosi.add.${notice}`)}
        </InlineMessage>
      ) : null}
      <InlineMessage tone="warning">{t('hub.gosi.add.final')}</InlineMessage>
      <Field label={t('hub.gosi.col.regime')} error={error('regime')} required>
        {(control) => (
          <Select {...control} name="regime" value={values.regime} disabled={saving} onChange={({ target }) => choose(target.value as Values['regime'])}>
            <option value="">{t('hub.gosi.add.choose')}</option>
            {REGIMES.map((regime) => (
              <option key={regime} value={regime}>
                {t(`hub.gosi.regime.${regime}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {text('effective_from', t('hub.gosi.col.from'), { type: 'date' })}
      <div role="status" aria-live="polite" className="empty:hidden">
        {locked ? <InlineMessage tone="warning">{t('hub.gosi.add.locked', { month: monthLabel(locked) })}</InlineMessage> : null}
      </div>
      <div className="grid gap-4 sm:grid-cols-2">
        {text('employee_rate_bp', t('hub.gosi.add.employee'), { inputMode: 'decimal' })}
        {text('employer_rate_bp', t('hub.gosi.add.employer'), { inputMode: 'decimal' })}
        {text('min_wage', t('hub.gosi.add.min'), { inputMode: 'decimal' })}
        {text('max_wage', t('hub.gosi.add.max'), { inputMode: 'decimal' })}
      </div>
      {text('note', t('hub.gosi.add.note'), { required: false })}
    </FormDialog>
  );
}
