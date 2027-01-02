import type { Schemas } from '@datropix/api-client';
import { useId, useState } from 'react';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useDateFormatters } from '@/lib/date';
import { type ApiFailure, callApi, type ClientResult, useApiLoad } from '@/lib/apiResult';
import { readAllPages } from '@/lib/apiPages';
import { readUnits } from '@/lib/numbers';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { sarInputValue } from '@/modules/payroll/payrollModel';
import { useMonthLabel } from '@/modules/time/timeUi';

type GosiRate = Schemas['GosiRate'];
type GosiRateInput = Schemas['GosiRateInput'];

type Branch = Schemas['GosiBranch'];
export const BRANCHES = ['ANNUITIES', 'SANED', 'HAZARDS'] as const satisfies readonly Branch[];
const SIDES = ['employee', 'employer'] as const;

export const REGIMES = ['SAUDI_LEGACY', 'SAUDI_NEW', 'NON_SAUDI'] as const satisfies ReadonlyArray<GosiRate['regime']>;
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
  /** The two rates are also given by branch. */
  split: boolean;
  branches: Record<Branch, { employee: string; employer: string }>;
  /** Whether the fixed monthly commission counts in the contribution wage; null = nobody chose: as the version of that day. */
  counts_commission: boolean | null;
}
/** What comes from the version that holds on the day, until somebody changes one of them. */
const OF_THE_DAY = ['employee_rate_bp', 'employer_rate_bp', 'min_wage', 'max_wage', 'split', 'branches'] as const satisfies ReadonlyArray<keyof Values>;
type Errors = Partial<Record<keyof Values, string>>;

const NO_BRANCHES: Values['branches'] = { ANNUITIES: { employee: '', employer: '' }, SANED: { employee: '', employer: '' }, HAZARDS: { employee: '', employer: '' } };
const EMPTY: Values = { counts_commission: null, split: false, branches: NO_BRANCHES, regime: '', effective_from: '', employee_rate_bp: '', employer_rate_bp: '', min_wage: '', max_wage: '', note: '' };

type LockedRun = Pick<Schemas['PayrollRun'], 'month' | 'period_end'>;

/** The latest month whose locked run the version would reach, were it not locked: from its date until the next version of the scheme. */
export function lockedMonth(runs: readonly LockedRun[], rates: readonly GosiRate[], { regime, effective_from: from }: Pick<Values, 'regime' | 'effective_from'>): string | null {
  if (!regime || !from) return null;
  const next = rates.filter((rate) => rate.regime === regime && rate.effective_from > from).map((rate) => rate.effective_from).sort()[0];
  const reached = runs.filter(({ period_end: end }) => end >= from && (!next || end < next)).map(({ month }) => month);
  return reached.sort().at(-1) ?? null;
}

/** The version that holds on a day, in a list in any order. */
export const versionOn = (rates: readonly GosiRate[], regime: GosiRate['regime'], day: string): GosiRate | undefined =>
  rates.filter((rate) => rate.regime === regime && rate.effective_from <= day).sort((a, b) => b.effective_from.localeCompare(a.effective_from))[0];

/** The first version after that day that somebody entered: it says itself whether the commission counts, a ready one goes on as before (`next_entered`). */
const nextEntered = (rates: readonly GosiRate[], regime: GosiRate['regime'], day: string): GosiRate | undefined =>
  rates.filter((rate) => rate.regime === regime && !rate.needs_verification && rate.effective_from > day).sort((a, b) => a.effective_from.localeCompare(b.effective_from))[0];

/** What a version says of the commission. */
export type CommissionChoice = Pick<GosiRateInput, 'regime' | 'effective_from'> & { counts_commission: boolean };

/** A later version of the company that ends this choice. */
export function choiceEnds(rates: readonly GosiRate[], { regime, effective_from: from, counts_commission: counts }: CommissionChoice): GosiRate | null {
  const next = nextEntered(rates, regime, from);
  return next && next.counts_commission !== counts ? next : null;
}

/** The figures of the version: the note may differ. */
const FIGURES = ['regime', 'effective_from', 'employee_rate_bp', 'employer_rate_bp', 'min_wage', 'max_wage'] as const;

/** The same split, in whatever order; none is none. */
const sameBranches = (one: GosiRate['branches'], other: GosiRate['branches']) =>
  BRANCHES.every((branch) => {
    const [a, b] = [one, other].map((all) => all?.find((rate) => rate.branch === branch));
    return (a?.employee_rate_bp ?? 0) === (b?.employee_rate_bp ?? 0) && (a?.employer_rate_bp ?? 0) === (b?.employer_rate_bp ?? 0);
  }) && Boolean(one?.length) === Boolean(other?.length);
const sameVersion = (rate: GosiRate, input: GosiRateInput) => FIGURES.every((key) => rate[key] === input[key]) && rate.counts_commission === (input.counts_commission ?? rate.counts_commission) && sameBranches(rate.branches, input.branches);

const typedShare = (text: string) => {
  const value = text.trim() ? readUnits(text, { decimals: 2, digits: 3 }) : 0;
  return value === null || value > FULL ? null : value;
};

/** The rates by branch, or what is wrong with them: an empty field takes nothing, and both sides add up to the two rates. */
function readBranches({ branches }: Values, rates: { employee: number; employer: number }): { branches: Schemas['GosiBranchRate'][]; error?: string } {
  const read = BRANCHES.map((branch) => ({ branch, employee: typedShare(branches[branch].employee), employer: typedShare(branches[branch].employer) }));
  if (read.some(({ employee, employer }) => employee === null || employer === null)) return { branches: [], error: 'branchShare' };
  const given = read.map((one) => ({ branch: one.branch, employee_rate_bp: one.employee ?? 0, employer_rate_bp: one.employer ?? 0 })).filter((one) => one.employee_rate_bp + one.employer_rate_bp > 0);
  const sum = (side: 'employee_rate_bp' | 'employer_rate_bp') => given.reduce((all, one) => all + one[side], 0);
  if (given.length === 0) return { branches: [], error: 'branchEmpty' };
  return { branches: given, ...(sum('employee_rate_bp') === rates.employee && sum('employer_rate_bp') === rates.employer ? {} : { error: 'branchSum' }) };
}

/** The figures of the scheme that hold on a day are the start: most new versions change one of them. */
function figuresOn(rates: readonly GosiRate[], regime: Values['regime'], day: string): Pick<Values, 'employee_rate_bp' | 'employer_rate_bp' | 'min_wage' | 'max_wage' | 'split' | 'branches'> {
  const now = regime ? versionOn(rates, regime, day) : undefined;
  return {
    employee_rate_bp: now ? String(now.employee_rate_bp / 100) : '',
    employer_rate_bp: now ? String(now.employer_rate_bp / 100) : '',
    min_wage: now ? sarInputValue(now.min_wage) : '',
    max_wage: now ? sarInputValue(now.max_wage) : '',
    split: Boolean(now?.branches?.length),
    branches: Object.fromEntries(
      BRANCHES.map((branch) => {
        const one = now?.branches?.find((rate) => rate.branch === branch);
        return [branch, { employee: one ? String(one.employee_rate_bp / 100) : '', employer: one ? String(one.employer_rate_bp / 100) : '' }];
      }),
    ) as Values['branches'],
  };
}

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
  const input: GosiRateInput = {
    regime: values.regime || 'SAUDI_LEGACY',
    effective_from: values.effective_from,
    employee_rate_bp: share('employee_rate_bp'),
    employer_rate_bp: share('employer_rate_bp'),
    min_wage: wage('min_wage'),
    max_wage: wage('max_wage'),
    note: values.note.trim() || null,
    counts_commission: values.counts_commission,
  };
  if (!errors.min_wage && !errors.max_wage && input.min_wage > input.max_wage) errors.min_wage = 'order';
  if (values.split) {
    const split = readBranches(values, { employee: input.employee_rate_bp, employer: input.employer_rate_bp });
    input.branches = split.branches;
    // Against rates that do not read there is nothing to add up.
    if (split.error && !(split.error === 'branchSum' && (errors.employee_rate_bp || errors.employer_rate_bp))) errors.branches = split.error;
  }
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
  start,
  onClose,
  onFresh,
  onSaved,
}: {
  rates: readonly GosiRate[];
  today: string;
  /** The same choice for another scheme: its figures of that day, with this choice. */
  start?: CommissionChoice;
  onClose: () => void;
  /** The list of now, when nothing was saved. */
  onFresh: (rates: GosiRate[]) => void;
  onSaved: (rates: GosiRate[] | null, saved: GosiRateInput & CommissionChoice) => void;
}) {
  const { t } = useAdminTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const id = useId();
  const monthLabel = useMonthLabel();
  const dates = useDateFormatters();
  // Who may read the runs is told of the locked months; for the others, and when they cannot be read, the text above says the rule.
  const mayReadRuns = can(PERMISSION.payrollRunRead);
  const { state: runs } = useApiLoad(
    async (): Promise<ClientResult<LockedRun[]>> =>
      mayReadRuns ? readAllPages((cursor) => client.GET('/v1/payroll/runs', { params: { query: { status: 'LOCKED', limit: 200, cursor } } })) : { data: [], response: new Response() },
    [client, mayReadRuns],
  );
  const [values, setValues] = useState<Values>(() => (start ? { ...EMPTY, ...figuresOn(rates, start.regime, start.effective_from), ...start } : EMPTY));
  /** One of the figures is the reader's own: another date leaves them all as they are. */
  const [typed, setTyped] = useState(false);
  const [errors, setErrors] = useState<Errors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<'notSaved' | 'unknown' | 'busy' | null>(null);

  function set(change: Partial<Values>) {
    setValues((now) => ({ ...now, ...change }));
    // The branches add up to the rates: another rate is another sum.
    const rates = 'employee_rate_bp' in change || 'employer_rate_bp' in change || 'split' in change;
    setErrors((now) => Object.fromEntries(Object.entries(now).filter(([key]) => !(key in change) && !(rates && key === 'branches'))));
    setFailure(null);
    setNotice(null);
  }

  /** What the reader changed. The figures go with the date, like the commission, as long as none of them is his own. */
  function change<Key extends keyof Values>(key: Key, value: Values[Key]) {
    if (OF_THE_DAY.some((one) => one === key)) setTyped(true);
    set({ ...(key === 'effective_from' && !typed ? figuresOn(rates, values.regime, String(value) || today) : {}), [key]: value });
  }

  // Unless somebody chooses, the commission goes on as on the day of the version, whichever day that becomes.
  const countsNow = values.regime ? (versionOn(rates, values.regime, values.effective_from || today)?.counts_commission ?? false) : false;
  const counts = values.counts_commission ?? countsNow;
  const ends = values.regime && values.effective_from ? choiceEnds(rates, { regime: values.regime, effective_from: values.effective_from, counts_commission: counts }) : null;

  async function submit(): Promise<boolean> {
    const { input: read, errors: wrong } = readGosiRate(values);
    // What is on screen is what is sent, also when somebody else has just changed it.
    const input = read && { ...read, counts_commission: counts };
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
    if ((lost || duplicate) && list.ok && list.data.items.some((rate) => sameVersion(rate, input))) {
      onSaved(list.data.items, input);
      return false;
    }
    if (list.ok) onFresh(list.data.items);
    if (lost) {
      setNotice(list.ok ? 'notSaved' : 'unknown');
      return false;
    }
    if (sent.failure.details.some(({ code }) => code === 'PAYROLL_BUSY')) {
      setNotice('busy');
      return false;
    }
    const refused: Errors = {};
    for (const { field, code } of sent.failure.details) {
      if (field in EMPTY) refused[field as keyof Values] = code === 'DUPLICATE' ? (list.ok ? 'duplicate' : 'duplicateUnread') : code === 'LOCKED_MONTH' ? 'lockedMonth' : 'refused';
    }
    setErrors(refused);
    setFailure(sent.failure);
    return Object.keys(refused).length > 0;
  }

  const locked = runs.status === 'ready' ? lockedMonth(runs.data, rates, values) : null;
  // The commission changes in no locked month; everything else of a version may begin before one.
  const closed = runs.status === 'ready' && counts !== countsNow ? lockedMonth(runs.data, rates.filter((rate) => !rate.needs_verification), values) : null;
  const error = (key: keyof Values) => (errors[key] ? t(`hub.gosi.add.error.${errors[key]}`) : undefined);
  const text = (key: Exclude<keyof Values, 'regime' | 'split' | 'branches' | 'counts_commission'>, label: string, more: { type?: string; inputMode?: 'decimal'; required?: boolean } = {}) => (
    <Field label={label} error={error(key)} required={more.required ?? true}>
      {(control) => <Input {...control} name={key} type={more.type} inputMode={more.inputMode} value={values[key]} disabled={saving} onChange={({ target }) => change(key, target.value)} />}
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
          <Select {...control} name="regime" value={values.regime} disabled={saving} onChange={({ target: { value } }) => {
              setTyped(false);
              set({ regime: value as Values['regime'], ...figuresOn(rates, value as Values['regime'], values.effective_from || today), counts_commission: null });
            }}>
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
        {closed ? (
          <InlineMessage tone="warning">{t('hub.gosi.add.commissionLocked', { month: monthLabel(closed) })}</InlineMessage>
        ) : locked ? (
          <InlineMessage tone="warning">{t('hub.gosi.add.locked', { month: monthLabel(locked) })}</InlineMessage>
        ) : null}
      </div>
      <div className="grid gap-4 sm:grid-cols-2">
        {text('employee_rate_bp', t('hub.gosi.add.employee'), { inputMode: 'decimal' })}
        {text('employer_rate_bp', t('hub.gosi.add.employer'), { inputMode: 'decimal' })}
        {text('min_wage', t('hub.gosi.add.min'), { inputMode: 'decimal' })}
        {text('max_wage', t('hub.gosi.add.max'), { inputMode: 'decimal' })}
      </div>
      {values.regime ? (
        <div>
          <label className="flex min-h-(--control-height) items-center gap-2 text-sm max-md:min-h-11">
            <input type="checkbox" name="counts_commission" className="size-4 shrink-0 accent-primary" aria-describedby={`${id}-commission`} checked={counts} disabled={saving} onChange={({ target }) => set({ counts_commission: target.checked })} />
            {t('hub.gosi.add.commission')}
          </label>
          <p id={`${id}-commission`} className="text-xs text-muted-foreground">
            {t('hub.gosi.add.commissionHint')}
          </p>
          <div role="status" className="mt-2 empty:hidden">
            {ends ? <InlineMessage tone="warning">{t(`hub.gosi.commission.${ends.counts_commission ? 'laterOn' : 'laterOff'}`, { date: dates.civil(ends.effective_from) })}</InlineMessage> : null}
          </div>
        </div>
      ) : null}
      <div>
        <label className="flex min-h-(--control-height) items-center gap-2 text-sm max-md:min-h-11">
          <input type="checkbox" name="split" className="size-4 accent-primary" aria-describedby={`${id}-split`} checked={values.split} disabled={saving} onChange={({ target }) => change('split', target.checked)} />
          {t('hub.gosi.add.split')}
        </label>
        <p id={`${id}-split`} className="text-xs text-muted-foreground">
          {t('hub.gosi.add.splitHint')}
        </p>
      </div>
      {values.split ? (
        <fieldset className="flex flex-col gap-4" aria-describedby={errors.branches ? `${id}-branches` : undefined}>
          <legend className="mb-2 text-sm font-medium">{t('hub.gosi.add.splitTitle')}</legend>
          {BRANCHES.map((branch) => (
            <div key={branch} className="grid grid-cols-2 gap-4">
              {SIDES.map((side) => (
                <Field key={side} label={`${t(`hub.gosi.branch.${branch}`)}: ${t(`hub.gosi.add.${side}`)}`}>
                  {(control) => (
                    <Input
                      {...control}
                      name={`${branch}_${side}`}
                      inputMode="decimal"
                      aria-invalid={errors.branches ? true : undefined}
                      value={values.branches[branch][side]}
                      disabled={saving}
                      onChange={({ target }) => change('branches', { ...values.branches, [branch]: { ...values.branches[branch], [side]: target.value } })}
                    />
                  )}
                </Field>
              ))}
            </div>
          ))}
          {errors.branches ? (
            <p id={`${id}-branches`} className="text-xs font-medium text-danger-fg">
              {error('branches')}
            </p>
          ) : null}
        </fieldset>
      ) : null}
      {text('note', t('hub.gosi.add.note'), { required: false })}
    </FormDialog>
  );
}
