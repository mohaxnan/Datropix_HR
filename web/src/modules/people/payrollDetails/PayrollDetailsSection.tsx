import { LandmarkIcon, PencilIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useMoney } from '../ContractDialog';
import { FormDialog } from '../FormDialog';
import { PEOPLE_PATHS } from '../paths';
import { DetailList, Ltr, masked } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import {
  DESTINATION_FIELDS,
  type DetailsErrors,
  type DetailsField,
  type DetailsValues,
  type PayrollDetails,
  type PayrollDetailsInput,
  type PriorPeriods,
  SALARY_DESTINATIONS,
  type SalaryDestination,
  accountGap,
  detailsServerErrors,
  detailsValues,
  droppedNumber,
  keptNumbers,
  lastFour,
  toDetailsInput,
  validateDetails,
} from './payrollDetailsModel';

const load = (client: ReturnType<typeof useApiClient>, employeeId: string) =>
  client.GET('/v1/people/employees/{employee_id}/payroll-details', { params: { path: { employee_id: employeeId } } });
const save = (client: ReturnType<typeof useApiClient>, employeeId: string, body: PayrollDetailsInput) =>
  client.PUT('/v1/people/employees/{employee_id}/payroll-details', { params: { path: { employee_id: employeeId } }, body });

/**
 * Where the salary of one employee goes (bank account in the Kingdom, payroll card, account abroad or cash) and his GOSI
 * facts (T-0244 S8), in his file's Pay tab. The card and foreign account numbers are shown masked to the last 4 (the
 * reveal comes with #818); they stay in this section's state only and are never logged or stored in the browser.
 */
export function PayrollDetailsSection({ employeeId }: { employeeId: string }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const details = useApiLoad(() => load(client, employeeId), [client, employeeId]);
  const [editing, setEditing] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const mayWrite = can(PERMISSION.employeeWrite);

  let body: ReactNode;
  if (details.state.status === 'loading') body = <LoadingState lines={3} label={t('payrollDetails.loading')} />;
  else if (details.state.status === 'failed') {
    body = <ApiFailureState failure={details.state.failure} onRetry={details.reload} headingLevel={3} />;
  } else {
    body = <DetailsView details={details.state.data} employeeId={employeeId} mayWrite={mayWrite} />;
  }

  return (
    <section aria-labelledby="payroll-details-title" className="flex flex-col gap-4 rounded-card border border-border p-4">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <h2 id="payroll-details-title" className="flex items-center gap-2 text-base font-semibold">
            <LandmarkIcon className="size-4" aria-hidden="true" />
            {t('payrollDetails.title')}
          </h2>
          <p className="text-sm text-muted-foreground">{t('payrollDetails.about')}</p>
        </div>
        {mayWrite && details.state.status === 'ready' ? (
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => {
              setNotice(null);
              setEditing(true);
            }}
          >
            <PencilIcon aria-hidden="true" />
            {t('payrollDetails.edit')}
          </Button>
        ) : null}
      </div>
      <div role="status" aria-live="polite">
        {notice ? <InlineMessage tone="success">{notice}</InlineMessage> : null}
      </div>
      {body}
      {editing && details.state.status === 'ready' ? (
        <DetailsDialog
          employeeId={employeeId}
          details={details.state.data}
          onClose={() => setEditing(false)}
          onSaved={(saved) => {
            details.setData(saved);
            setEditing(false);
            setNotice(t('payrollDetails.saved'));
          }}
        />
      ) : null}
    </section>
  );
}

function DetailsView({ details, employeeId, mayWrite }: { details: PayrollDetails; employeeId: string; mayWrite: boolean }) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const money = useMoney();
  const destination = details.salary_destination;
  const gap = accountGap(details);
  const account: Array<{ label: string; value: ReactNode }> =
    destination === 'BANK_ACCOUNT_KSA'
      ? [
          {
            label: t('payrollDetails.field.iban'),
            value: details.has_iban ? (
              <span className="inline-flex flex-wrap items-center gap-2">
                {t('payrollDetails.ibanOnFile')}
                {mayWrite ? (
                  <Link href={PEOPLE_PATHS.editEmployee(employeeId, 'iban')} className="font-medium text-primary underline underline-offset-4">
                    {t('payrollDetails.changeIban')}
                  </Link>
                ) : null}
              </span>
            ) : null,
          },
        ]
      : destination === 'PAYROLL_CARD'
        ? [{ label: t('payrollDetails.field.payroll_card_number'), value: masked(details.payroll_card_number) }]
        : destination === 'FOREIGN_BANK_ACCOUNT'
          ? [
              { label: t('payrollDetails.field.foreign_account'), value: masked(details.foreign_account) },
              { label: t('payrollDetails.field.foreign_bank_bic'), value: details.foreign_bank_bic ? <Ltr>{details.foreign_bank_bic}</Ltr> : null },
              { label: t('payrollDetails.field.foreign_bank_name'), value: details.foreign_bank_name },
            ]
          : [];
  return (
    <div className="flex flex-col gap-4">
      <DetailList
        items={[
          { label: t('payrollDetails.field.salary_destination'), value: t(`payrollDetails.destination.${destination}`) },
          ...account,
          { label: t('payrollDetails.field.gosi_prior_periods'), value: t(`payrollDetails.prior.${priorChoice(details.gosi_prior_periods)}`) },
          {
            label: t('payrollDetails.field.gosi_registered_wage'),
            value: details.gosi_registered_wage === null ? null : money(details.gosi_registered_wage),
          },
          {
            label: t('payrollDetails.field.gosi_registered_wage_on'),
            value: details.gosi_registered_wage_on ? dates.civil(details.gosi_registered_wage_on) : null,
          },
        ]}
      />
      {gap ? (
        <InlineMessage tone={gap === 'cash' ? 'info' : 'warning'} role="status">
          <p>{t(`payrollDetails.gap.${gap}`)}</p>
          {gap === 'noIban' ? (
            <Link href={PEOPLE_PATHS.editEmployee(employeeId, 'iban')} className="font-medium underline underline-offset-4">
              {t('payrollDetails.addIban')}
            </Link>
          ) : null}
        </InlineMessage>
      ) : null}
    </div>
  );
}

const priorChoice = (value: boolean | null): PriorPeriods => (value === null ? 'DERIVE' : value ? 'YES' : 'NO');

function DetailsDialog({
  employeeId,
  details,
  onClose,
  onSaved,
}: {
  employeeId: string;
  details: PayrollDetails;
  onClose: () => void;
  onSaved: (saved: PayrollDetails) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const [values, setValues] = useState<DetailsValues>(() => detailsValues(details));
  const [errors, setErrors] = useState<DetailsErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const destination = values.salary_destination;
  const shown = DESTINATION_FIELDS[destination];
  const dropped = droppedNumber(details, destination);
  const cardLast4 = lastFour(details, 'payroll_card_number');
  const foreignLast4 = lastFour(details, 'foreign_account');

  function set(field: DetailsField, value: string) {
    setValues((prev) => ({ ...prev, [field]: value }));
    if (errors[field]) setErrors((prev) => ({ ...prev, [field]: undefined }));
  }

  async function submit(): Promise<boolean> {
    setFailure(null);
    const found = validateDetails(values);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const outcome = await callApi(() => save(client, employeeId, toDetailsInput(values, keptNumbers(details))));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const fieldErrors = detailsServerErrors(outcome.failure.details);
    setErrors(fieldErrors);
    setFailure(outcome.failure);
    return Object.keys(fieldErrors).length > 0;
  }

  const withKeep = (hint: string, last4: string | null) => (last4 ? `${hint} ${t('payrollDetails.hint.keepNumber', { last4 })}` : hint);

  const text = (
    field: DetailsField,
    { hint, type = 'text', ltr = true, inputMode }: { hint?: string; type?: string; ltr?: boolean; inputMode?: 'decimal' | 'numeric' } = {},
  ) => (
    <Field key={field} label={t(`payrollDetails.field.${field}`)} hint={hint} error={errors[field] ? t(errors[field]!) : undefined}>
      {(control) => (
        <Input
          {...control}
          name={field}
          type={type}
          dir={ltr ? 'ltr' : undefined}
          autoComplete="off"
          spellCheck={false}
          inputMode={inputMode}
          value={values[field] as string}
          onChange={(event) => set(field, event.target.value)}
        />
      )}
    </Field>
  );

  return (
    <FormDialog
      title={t('payrollDetails.editTitle')}
      description={t('payrollDetails.editAbout')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
    >
      <Field
        label={t('payrollDetails.field.salary_destination')}
        hint={t(`payrollDetails.destinationHint.${destination}`)}
        error={errors.salary_destination ? t(errors.salary_destination) : undefined}
        required
      >
        {(control) => (
          <Select {...control} name="salary_destination" value={destination} onChange={(event) => set('salary_destination', event.target.value as SalaryDestination)}>
            {SALARY_DESTINATIONS.map((one) => (
              <option key={one} value={one}>
                {t(`payrollDetails.destination.${one}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {dropped ? (
        <div data-drop={dropped}>
          <InlineMessage tone="warning">
            {t(dropped === 'payroll_card_number' ? 'payrollDetails.dropCard' : 'payrollDetails.dropForeign')}
          </InlineMessage>
        </div>
      ) : null}
      {destination === 'BANK_ACCOUNT_KSA' ? (
        <p className="text-sm text-muted-foreground">
          {t(details.has_iban ? 'payrollDetails.ibanKept' : 'payrollDetails.ibanMissing')} {t('payrollDetails.ibanWhere')}
        </p>
      ) : null}
      {shown.includes('payroll_card_number')
        ? text('payroll_card_number', { hint: withKeep(t('payrollDetails.hint.card'), cardLast4), inputMode: 'numeric' })
        : null}
      {shown.includes('foreign_account') ? text('foreign_account', { hint: withKeep(t('payrollDetails.hint.foreignAccount'), foreignLast4) }) : null}
      {shown.includes('foreign_bank_bic') ? text('foreign_bank_bic', { hint: t('payrollDetails.hint.bic') }) : null}
      {shown.includes('foreign_bank_name') ? text('foreign_bank_name', { hint: t('payrollDetails.hint.bankName'), ltr: false }) : null}
      <fieldset className="flex flex-col gap-4">
        <legend className="mb-1 text-sm font-medium">{t('payrollDetails.gosi')}</legend>
        <Field label={t('payrollDetails.field.gosi_prior_periods')} hint={t('payrollDetails.hint.prior')}>
          {(control) => (
            <Select
              {...control}
              name="gosi_prior_periods"
              value={values.gosi_prior_periods}
              onChange={(event) => set('gosi_prior_periods', event.target.value)}
            >
              {(['DERIVE', 'YES', 'NO'] as const).map((one) => (
                <option key={one} value={one}>
                  {t(`payrollDetails.prior.${one}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
          {text('gosi_registered_wage', { hint: t('payrollDetails.hint.wage'), inputMode: 'decimal' })}
          {text('gosi_registered_wage_on', { type: 'date' })}
        </div>
      </fieldset>
    </FormDialog>
  );
}
