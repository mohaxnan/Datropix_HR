import type { ApiClient } from '@datropix/api-client';
import { useState } from 'react';
import { LoadingState } from '@/components/states';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useMoney } from '../ContractDialog';
import { FormDialog } from '../FormDialog';
import { peopleApi } from '../peopleApi';
import type { Contract } from '../peopleTypes';
import { useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { ReasonField } from './ReasonField';
import { type ContractDecision, type ContractEndTerms, type ReviewDecision, type ReviewRow, reviewsApi } from './reviewsApi';
import { useSubjectLabel } from './reviewsUi';
import {
  type ContractPay,
  type DecisionErrors,
  type DecisionValues,
  OPENS_EXIT_CASE,
  REASON_MAX,
  type RenewalField,
  decisionRefusal,
  decisionsFor,
  defaultLastDay,
  lastDayCap,
  notRenewEarly,
  defaultRenewalEnd,
  emptyDecision,
  nextPeriodPreview,
  renewalStart,
  toDecisionInput,
  validateDecision,
} from './reviewsModel';

interface Props {
  row: ReviewRow;
  /** Today in Saudi Arabia, as the list said (`as_of`). */
  today: string;
  mayOpenExitCase: boolean;
  onClose: () => void;
  /** The row changed under the reader (decided, no longer due): the list is read again. */
  onStale: () => void;
  onDecided: (decision: ContractDecision) => void;
}

/** The contract to decide on, and the pay a renewal goes on with: the one of its last day (T-0278); null = not known here. */
interface Renewed {
  contract: Contract | null;
  pay: ContractPay | null;
}

/** The contract shows today's pay. One whose pay changes from a date is asked for its last day, by a reader who may. */
async function readRenewed(client: ApiClient, row: ReviewRow, mayReadPay: boolean): Promise<ClientResult<Renewed>> {
  const { data, response, error } = await peopleApi.listContracts(client, row.employee_id);
  if (!data) return { response, error };
  const contract = data.items.find((one) => one.id === row.contract_id) ?? null;
  if (!contract?.pay_is_dated) return { response, data: { contract, pay: contract } };
  const day = contract.end_date;
  const last = day && mayReadPay ? await callApi(() => reviewsApi.payOn(client, row.employee_id, day)) : null;
  return { response, data: { contract, pay: last?.ok && last.data.contract_id === contract.id ? last.data : null } };
}

/**
 * Record one decision on a probation end or a contract end. The contract (for the pay a renewal keeps) and its end
 * terms (named periods, renewal clause) are read first; the form works without them, it only says less.
 */
export function DecideDialog(props: Props) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { row } = props;
  const { can } = usePermissions();
  const mayReadPay = can(PERMISSION.employeeWrite) && can(PERMISSION.payrollRunRead);
  const contracts = useApiLoad(() => readRenewed(client, row, mayReadPay), [client, row.employee_id, row.contract_id, mayReadPay]);
  const terms = useApiLoad(() => reviewsApi.endTerms(client, row.employee_id, row.contract_id), [client, row.employee_id, row.contract_id]);
  if (contracts.state.status === 'loading' || terms.state.status === 'loading') {
    return (
      <FormDialog title={t('review.dialog.title')} saving={false} failure={null} hasErrors={false} onClose={props.onClose} onSubmit={() => false}>
        <LoadingState lines={4} />
      </FormDialog>
    );
  }
  const { contract, pay } = contracts.state.status === 'ready' ? contracts.state.data : { contract: null, pay: null };
  return <DecideForm {...props} contract={contract} pay={pay} terms={terms.state.status === 'ready' ? terms.state.data : null} />;
}

function DecideForm({
  row,
  today,
  mayOpenExitCase,
  onClose,
  onStale,
  onDecided,
  contract,
  pay,
  terms,
}: Props & Renewed & { terms: ContractEndTerms | null }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const { pick } = useBilingual();
  const subject = useSubjectLabel();
  const choices = decisionsFor(row, { mayOpenExitCase });
  const [values, setValues] = useState<DecisionValues>(() => emptyDecision(contract, choices.length === 1 ? (choices[0] ?? '') : '', pay));
  const [errors, setErrors] = useState<DecisionErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refusal, setRefusal] = useState<{ message: string; stale: boolean } | null>(null);

  const name = pick(row.full_name_ar, row.full_name_en);
  const decision = values.decision;

  function choose(next: ReviewDecision) {
    setValues((prev) => ({ ...prev, decision: next, last_working_day: '' }));
    setErrors({});
    setRefusal(null);
  }

  async function submit(): Promise<boolean> {
    setFailure(null);
    setRefusal(null);
    const found = validateDecision(values, row, { today });
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const outcome = await callApi(() => reviewsApi.decide(client, toDecisionInput(row, values, contract)));
    setSaving(false);
    if (outcome.ok) {
      onDecided(outcome.data);
      return false;
    }
    const known = decisionRefusal(outcome.failure);
    setErrors(known.errors);
    if (known.message) setRefusal({ message: known.message, stale: known.reread });
    else if (Object.keys(known.errors).length === 0) setFailure(outcome.failure);
    return Object.keys(known.errors).length > 0;
  }

  return (
    <FormDialog
      title={t('review.dialog.titleFor', { name })}
      description={t('review.dialog.facts', { what: subject(row), date: dates.civil(row.due_date) })}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('review.dialog.submit')}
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
      {row.late && row.legal_effect ? (
        <InlineMessage tone="danger">{t(`review.effect.${row.legal_effect}`, { date: dates.civil(row.due_date) })}</InlineMessage>
      ) : null}
      <fieldset className="flex flex-col gap-2" aria-describedby={errors.decision ? 'decision-error' : undefined}>
        <legend className="mb-1 text-sm font-medium">
          {t('review.dialog.decision')}
          <span aria-hidden="true" className="text-danger-fg">
            {' '}*
          </span>
        </legend>
        {choices.map((choice) => (
          <label key={choice} className="flex min-h-(--control-height) items-start gap-2 text-sm">
            <input
              type="radio"
              name="decision"
              className="mt-1 size-4 accent-primary"
              checked={decision === choice}
              aria-invalid={errors.decision ? true : undefined}
              onChange={() => choose(choice)}
            />
            <span className="flex flex-col">
              <span className="font-medium">{t(`review.decision.${choice}`)}</span>
              <span className="text-xs text-muted-foreground">{t(`review.short.${choice}`)}</span>
            </span>
          </label>
        ))}
        {errors.decision ? (
          <p id="decision-error" className="text-xs font-medium text-danger-fg">
            {t(errors.decision)}
          </p>
        ) : null}
        {choices.length < row.offered.length ? <p className="text-xs text-muted-foreground">{t('review.endingNeedsExitRight')}</p> : null}
      </fieldset>
      {decision ? <Meaning row={row} decision={decision} today={today} contract={contract} terms={terms} lastDay={values.last_working_day} /> : null}
      {decision && OPENS_EXIT_CASE.has(decision) ? (
        <Field
          label={t('review.dialog.lastDay')}
          hint={t('review.dialog.lastDayHint', { date: dates.civil(defaultLastDay(row, decision, today) ?? today) })}
          error={errors.last_working_day ? t(errors.last_working_day, { date: dates.civil(row.due_date) }) : undefined}
        >
          {(control) => (
            <Input
              {...control}
              name="last_working_day"
              type="date"
              dir="ltr"
              min={today}
              max={lastDayCap(row, decision, today) ?? undefined}
              value={values.last_working_day}
              onChange={(event) => setValues((prev) => ({ ...prev, last_working_day: event.target.value }))}
            />
          )}
        </Field>
      ) : null}
      {decision === 'RENEW' ? (
        <RenewalFields
          row={row}
          contract={contract}
          pay={pay}
          clauseMonths={terms?.renewal_clause_months ?? null}
          values={values}
          errors={errors}
          onChange={(field, value) => {
            setValues((prev) => ({ ...prev, renewal: { ...prev.renewal, [field]: value } }));
            if (errors[field]) setErrors((prev) => ({ ...prev, [field]: undefined }));
          }}
        />
      ) : null}
      <ReasonField
        label={t('review.dialog.reason')}
        hint={t('review.dialog.reasonHint', { max: REASON_MAX })}
        error={errors.reason ? t(errors.reason, { max: REASON_MAX }) : undefined}
        value={values.reason}
        maxLength={REASON_MAX}
        onChange={(reason) => setValues((prev) => ({ ...prev, reason }))}
      />
    </FormDialog>
  );
}

/** What the chosen decision does to the contract and the probation, in exact words, and what the system does not do. */
function Meaning({
  row,
  decision,
  today,
  contract,
  terms,
  lastDay,
}: {
  row: ReviewRow;
  decision: ReviewDecision;
  today: string;
  contract: Contract | null;
  terms: ContractEndTerms | null;
  /** The last working day typed so far (END / NOT_RENEW). */
  lastDay: string;
}) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const date = dates.civil(row.due_date);
  const lines: string[] = [];
  const early = decision === 'NOT_RENEW' && notRenewEarly(row, lastDay, today);
  switch (decision) {
    case 'CONFIRM':
      lines.push(t(row.late ? 'review.meaning.CONFIRM_late' : 'review.meaning.CONFIRM', { date }));
      break;
    case 'EXTEND': {
      const preview = nextPeriodPreview(row, terms);
      lines.push(
        preview
          ? t('review.meaning.EXTEND', { days: preview.days, date: dates.civil(preview.earliest) })
          : t('review.meaning.EXTEND_unknown'),
      );
      lines.push(t('review.meaning.EXTEND_rule'));
      break;
    }
    case 'END':
      lines.push(t('review.meaning.END'), t('review.meaning.END_platform'));
      break;
    case 'RENEW':
      lines.push(t('review.meaning.RENEW', { date: dates.civil(renewalStart(row)) }), t('review.meaning.RENEW_platform'));
      break;
    case 'NOT_RENEW':
      lines.push(t('review.meaning.NOT_RENEW', { date }));
      if (terms?.renewal_clause_months) lines.push(t('review.meaning.NOT_RENEW_clause'));
      if (row.due_date < today) lines.push(t('review.meaning.NOT_RENEW_late'));
      if (early) lines.push(t('review.meaning.NOT_RENEW_early'));
      break;
  }
  if (OPENS_EXIT_CASE.has(decision)) lines.push(t('review.meaning.exitCase'));
  return (
    <InlineMessage tone={decision === 'NOT_RENEW' && (row.due_date < today || early) ? 'warning' : 'info'} className="flex flex-col gap-1.5">
      <p className="font-medium">{t('review.meaning.title')}</p>
      {lines.map((line) => (
        <p key={line}>{line}</p>
      ))}
      {decision === 'RENEW' && row.may_become_open_ended ? <p>{t('review.mayBecomeOpenEnded')}</p> : null}
      {decision === 'RENEW' && !contract ? <p>{t('review.meaning.RENEW_noContract')}</p> : null}
    </InlineMessage>
  );
}

function RenewalFields({
  row,
  contract,
  pay,
  clauseMonths,
  values,
  errors,
  onChange,
}: {
  row: ReviewRow;
  contract: Contract | null;
  pay: ContractPay | null;
  clauseMonths: number | null;
  values: DecisionValues;
  errors: DecisionErrors;
  onChange: (field: RenewalField, value: string) => void;
}) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const money = useMoney();
  const renewal = values.renewal;
  const fixed = renewal.contract_type === 'FIXED';
  const defaultEnd = defaultRenewalEnd(row, contract, clauseMonths);
  const field = (name: RenewalField, { type = 'text', hint, isMoney = false }: { type?: string; hint?: string; isMoney?: boolean } = {}) => (
    <Field label={t(`contractForm.field.${name}`)} hint={hint} error={errors[name] ? t(errors[name]!) : undefined}>
      {(control) => (
        <Input
          {...control}
          name={`renewal_${name}`}
          type={type}
          dir="ltr"
          inputMode={isMoney ? 'decimal' : name === 'weekly_hours' ? 'numeric' : undefined}
          autoComplete="off"
          min={type === 'date' ? renewalStart(row) : undefined}
          value={renewal[name]}
          onChange={(event) => onChange(name, event.target.value)}
        />
      )}
    </Field>
  );
  const payHint = (name: 'basic_salary' | 'housing_allowance' | 'other_allowances') => {
    if (!contract) return undefined;
    if (!contract.pay_is_dated) return t('review.renewal.now', { value: money(contract[name]) });
    return pay ? t('review.renewal.onLastDay', { value: money(pay[name]) }) : t('review.renewal.lastDayUnknown');
  };
  return (
    <fieldset className="flex flex-col gap-4">
      <legend className="mb-1 text-sm font-medium">{t('review.renewal.legend', { date: dates.civil(renewalStart(row)) })}</legend>
      <p className="text-xs text-muted-foreground">{t('review.renewal.sameAsNow')}</p>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <Field
          label={t('contractForm.field.contract_type')}
          hint={row.saudi ? undefined : t('review.renewal.nonSaudi')}
          error={errors.contract_type ? t(errors.contract_type) : undefined}
        >
          {(control) => (
            <Select {...control} name="renewal_contract_type" value={renewal.contract_type} onChange={(event) => onChange('contract_type', event.target.value)}>
              <option value="FIXED">{t('contractType.FIXED')}</option>
              {row.saudi ? <option value="INDEFINITE">{t('contractType.INDEFINITE')}</option> : null}
            </Select>
          )}
        </Field>
        {fixed
          ? field('end_date', {
              type: 'date',
              hint: defaultEnd
                ? t(clauseMonths ? 'review.renewal.endByClause' : 'review.renewal.endSameLength', { date: dates.civil(defaultEnd), months: clauseMonths })
                : t('review.renewal.endUnknown'),
            })
          : null}
        {field('weekly_hours', { hint: contract ? t('review.renewal.now', { value: contract.weekly_hours }) : undefined })}
        {field('basic_salary', { isMoney: true, hint: payHint('basic_salary') })}
        {field('housing_allowance', { isMoney: true, hint: payHint('housing_allowance') })}
        {field('other_allowances', { isMoney: true, hint: payHint('other_allowances') })}
      </div>
    </fieldset>
  );
}
