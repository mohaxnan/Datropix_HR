import { PencilIcon } from 'lucide-react';
import { useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { FormDialog } from '../FormDialog';
import type { Contract } from '../peopleTypes';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { type ContractEndTerms, reviewsApi } from './reviewsApi';
import {
  type EndTermsErrors,
  type EndTermsValues,
  MAX_CLAUSE_MONTHS,
  MAX_PROBATION_PERIODS,
  MAX_PROBATION_TOTAL_DAYS,
  endTermsRefusal,
  endTermsValues,
  firstPeriodOf,
  probationTotal,
  toEndTerms,
  validateEndTerms,
} from './reviewsModel';

/**
 * The terms of a contract that decide what its end allows (R-PR-02, R-PR-08, R-CT-06): the probation periods named at
 * signing and the renewal clause. Shown on each contract of the file's contract tab; changed by who changes contracts.
 */
export function EndTermsBlock(props: { employeeId: string; contract: Contract; mayWrite: boolean }) {
  // Probation periods need a probation; a renewal clause needs a fixed term.
  if (!props.contract.probation_end_date && props.contract.contract_type !== 'FIXED') return null;
  return <LoadedEndTerms {...props} />;
}

function LoadedEndTerms({ employeeId, contract, mayWrite }: { employeeId: string; contract: Contract; mayWrite: boolean }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => reviewsApi.endTerms(client, employeeId, contract.id), [client, employeeId, contract.id]);
  const [editing, setEditing] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  if (state.status === 'loading') return <p className="text-xs text-muted-foreground">{t('review.terms.loading')}</p>;
  if (state.status === 'failed') {
    return (
      <div className="flex flex-col gap-2">
        <SaveFailureMessage failure={state.failure} />
        <div>
          <Button variant="outline" size="sm" onClick={reload}>
            {t('review.terms.retry')}
          </Button>
        </div>
      </div>
    );
  }
  const terms = state.data;
  const periods = terms.probation_periods;
  return (
    <div className="flex flex-col gap-2 border-t border-border pt-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="text-sm font-semibold">{t('review.terms.title')}</h3>
        {mayWrite ? (
          <Button variant="ghost" size="sm" onClick={() => setEditing(true)}>
            <PencilIcon aria-hidden="true" />
            {t('review.terms.edit')}
          </Button>
        ) : null}
      </div>
      <dl className="grid grid-cols-1 gap-x-8 gap-y-2 text-sm sm:grid-cols-2">
        {contract.probation_end_date ? (
          <div className="flex flex-col gap-0.5">
            <dt className="text-xs font-medium text-muted-foreground">{t('review.terms.periods')}</dt>
            <dd>{periods && periods.length > 1 ? t('review.terms.periodsList', { list: periods.join(' + '), total: periods.reduce((a, b) => a + b, 0) }) : t('review.terms.onePeriod')}</dd>
          </div>
        ) : null}
        {contract.contract_type === 'FIXED' ? (
          <div className="flex flex-col gap-0.5">
            <dt className="text-xs font-medium text-muted-foreground">{t('review.terms.clause')}</dt>
            <dd>{terms.renewal_clause_months ? t('review.terms.clauseMonths', { count: terms.renewal_clause_months }) : t('review.terms.noClause')}</dd>
          </div>
        ) : null}
      </dl>
      {notice ? (
        <InlineMessage tone="success" role="status">
          {notice}
        </InlineMessage>
      ) : null}
      {editing ? (
        <EndTermsDialog
          employeeId={employeeId}
          contract={contract}
          terms={terms}
          onClose={() => setEditing(false)}
          onSaved={(saved) => {
            setData(saved);
            setEditing(false);
            setNotice(t('review.terms.saved'));
          }}
        />
      ) : null}
    </div>
  );
}

function EndTermsDialog({
  employeeId,
  contract,
  terms,
  onClose,
  onSaved,
}: {
  employeeId: string;
  contract: Contract;
  terms: ContractEndTerms;
  onClose: () => void;
  onSaved: (terms: ContractEndTerms) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const [values, setValues] = useState<EndTermsValues>(() => endTermsValues(terms));
  const [errors, setErrors] = useState<EndTermsErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const first = firstPeriodOf(contract, terms);
  const hasProbation = !!contract.probation_end_date;
  const fixed = contract.contract_type === 'FIXED';
  // The periods after the first one: at most MAX_PROBATION_PERIODS - 1 boxes.
  const more = Array.from({ length: MAX_PROBATION_PERIODS - 1 }, (_, index) => values.more[index] ?? '');

  async function submit(): Promise<boolean> {
    setFailure(null);
    setRefusal(null);
    const found = validateEndTerms(values, first);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const outcome = await callApi(() => reviewsApi.setEndTerms(client, employeeId, contract.id, toEndTerms(values, first)));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const known = endTermsRefusal(outcome.failure);
    setErrors(known.errors);
    if (known.message) setRefusal(known.message);
    else if (Object.keys(known.errors).length === 0) setFailure(outcome.failure);
    return Object.keys(known.errors).length > 0;
  }

  return (
    <FormDialog
      title={t('review.terms.dialogTitle')}
      description={t('review.terms.dialogDescription')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
    >
      {refusal ? (
        <InlineMessage tone="warning" role="alert">
          {t(refusal)}
        </InlineMessage>
      ) : null}
      {hasProbation ? (
        <fieldset className="flex flex-col gap-3">
          <legend className="mb-1 text-sm font-medium">{t('review.terms.periods')}</legend>
          <p className="text-xs text-muted-foreground">{t('review.terms.periodsRule', { max: MAX_PROBATION_TOTAL_DAYS })}</p>
          <p className="text-sm">{t('review.terms.first', { count: first ?? 0 })}</p>
          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
            {more.map((value, index) => (
              <Field key={index} label={t('review.terms.next', { n: index + 2 })} hint={t('review.terms.nextHint')} error={index === 0 && errors.periods ? t(errors.periods, { max: MAX_PROBATION_TOTAL_DAYS }) : undefined}>
                {(control) => (
                  <Input
                    {...control}
                    name={`period_${index + 2}`}
                    dir="ltr"
                    inputMode="numeric"
                    autoComplete="off"
                    value={value}
                    onChange={(event) => {
                      const next = [...more];
                      next[index] = event.target.value;
                      setValues((prev) => ({ ...prev, more: next }));
                      if (errors.periods) setErrors((prev) => ({ ...prev, periods: undefined }));
                    }}
                  />
                )}
              </Field>
            ))}
          </div>
          <p className="text-sm" aria-live="polite">
            {t('review.terms.total', { count: probationTotal(first, values), max: MAX_PROBATION_TOTAL_DAYS })}
          </p>
          <p className="text-xs text-muted-foreground">{t('review.terms.clearedOnChange')}</p>
        </fieldset>
      ) : null}
      {fixed ? (
        <fieldset className="flex flex-col gap-3">
          <legend className="mb-1 text-sm font-medium">{t('review.terms.clause')}</legend>
          <label className="flex min-h-(--control-height) items-center gap-2 text-sm">
            <input
              type="checkbox"
              className="size-4 accent-primary"
              checked={values.renews}
              onChange={(event) => setValues((prev) => ({ ...prev, renews: event.target.checked }))}
            />
            {t('review.terms.renews')}
          </label>
          {values.renews ? (
            <Field label={t('review.terms.months')} hint={t('review.terms.monthsHint', { max: MAX_CLAUSE_MONTHS })} error={errors.months ? t(errors.months, { max: MAX_CLAUSE_MONTHS }) : undefined} required>
              {(control) => (
                <Input
                  {...control}
                  name="renewal_clause_months"
                  dir="ltr"
                  inputMode="numeric"
                  autoComplete="off"
                  value={values.months}
                  onChange={(event) => {
                    setValues((prev) => ({ ...prev, months: event.target.value }));
                    if (errors.months) setErrors((prev) => ({ ...prev, months: undefined }));
                  }}
                />
              )}
            </Field>
          ) : null}
          <p className="text-xs text-muted-foreground">{t('review.terms.clauseMeaning')}</p>
        </fieldset>
      ) : null}
    </FormDialog>
  );
}
