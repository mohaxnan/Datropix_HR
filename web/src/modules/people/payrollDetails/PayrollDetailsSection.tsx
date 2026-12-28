import { LandmarkIcon, PencilIcon } from 'lucide-react';
import { type ReactNode, useId, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { ContractMoney, useMoney } from '../ContractDialog';
import { FormDialog } from '../FormDialog';
import { PEOPLE_PATHS } from '../paths';
import { DetailList, Ltr, masked } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import {
  DESTINATION_FIELDS,
  type DetailsErrors,
  type ValueField,
  type DetailsValues,
  type PayrollDetails,
  type PayrollDetailsInput,
  type PriorPeriods,
  type RevealField,
  SALARY_DESTINATIONS,
  type SalaryDestination,
  accountGap,
  detailsServerErrors,
  detailsValues,
  droppedNumber,
  gosiParts,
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
 * facts (T-0244 S8), in his file's Pay tab. The server sends the card and foreign account numbers masked (#818) and
 * they are shown to the last 4; they stay in this section's state only and are never logged or stored in the browser.
 */
export function PayrollDetailsSection({ employeeId }: { employeeId: string }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const details = useApiLoad(() => load(client, employeeId), [client, employeeId]);
  const [editing, setEditing] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  // A new read drops every number shown whole (the view remounts).
  const [revision, setRevision] = useState(0);
  const mayWrite = can(PERMISSION.employeeWrite);
  const mayReveal = can(PERMISSION.payrollDetailsReveal);

  let body: ReactNode;
  if (details.state.status === 'loading') body = <LoadingState lines={3} label={t('payrollDetails.loading')} />;
  else if (details.state.status === 'failed') {
    body = <ApiFailureState failure={details.state.failure} onRetry={details.reload} headingLevel={3} />;
  } else {
    body = <DetailsView key={revision} details={details.state.data} employeeId={employeeId} mayWrite={mayWrite} mayReveal={mayReveal} />;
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
            setRevision((value) => value + 1);
            setEditing(false);
            setNotice(t('payrollDetails.saved'));
          }}
        />
      ) : null}
    </section>
  );
}

/**
 * A masked number with «اعرض الرقم» for a reader with `people.payroll_details.reveal`: the whole number is asked for
 * (each call is audited), shown in place and dropped on «أخفِ الرقم» or when the view goes away. Never stored.
 */
function RevealNumber({ employeeId, field, value, mayReveal }: { employeeId: string; field: RevealField; value: string | null; mayReveal: boolean }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const [whole, setWhole] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  // The server answers null when the number was removed since this read (u840-7).
  const [gone, setGone] = useState(false);
  if (!value) return null;

  async function reveal() {
    if (busy) return;
    setBusy(true);
    setFailure(null);
    setGone(false);
    const outcome = await callApi(() =>
      client.POST('/v1/people/employees/{employee_id}/payroll-details/reveal', { params: { path: { employee_id: employeeId } }, body: { field } }),
    );
    setBusy(false);
    if (!outcome.ok) setFailure(outcome.failure);
    else if (outcome.data.value === null) setGone(true);
    else setWhole(outcome.data.value);
  }

  return (
    <span className="inline-flex flex-wrap items-center gap-2" data-reveal={field}>
      {whole ? <Ltr>{whole}</Ltr> : masked(value)}
      {mayReveal ? (
        // Never `disabled` while busy: the focused button would drop focus to the page (u840-5).
        <Button type="button" variant="link" size="sm" className="h-auto p-0" aria-disabled={busy} onClick={() => (whole ? setWhole(null) : void reveal())}>
          {whole ? t('payrollDetails.hideNumber') : t('payrollDetails.showNumber')}
        </Button>
      ) : null}
      {failure || gone ? (
        <span className="text-xs font-medium text-danger-fg" role="alert">
          {t(gone ? 'payrollDetails.revealNone' : failure?.kind === 'denied' ? 'payrollDetails.revealDenied' : 'payrollDetails.revealFailed')}
        </span>
      ) : null}
    </span>
  );
}

function DetailsView({
  details,
  employeeId,
  mayWrite,
  mayReveal,
}: {
  details: PayrollDetails;
  employeeId: string;
  mayWrite: boolean;
  mayReveal: boolean;
}) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const destination = details.salary_destination;
  const gap = accountGap(details);
  const amount = (value: number | null) => (value === null ? null : <ContractMoney halalas={value} />);
  const gosiRows: Array<{ label: string; value: ReactNode }> =
    details.gosi_registered_basic !== null
      ? [
          { label: t('payrollDetails.field.gosi_registered_basic'), value: amount(details.gosi_registered_basic) },
          { label: t('payrollDetails.field.gosi_registered_housing'), value: amount(details.gosi_registered_housing) },
          { label: t('payrollDetails.field.gosi_registered_commission'), value: amount(details.gosi_registered_commission) },
          { label: t('payrollDetails.field.gosi_registered_wage'), value: amount(details.gosi_registered_wage) },
        ]
      : [{ label: t('payrollDetails.field.gosi_registered_wage'), value: amount(details.gosi_registered_wage) }];
  const account: Array<{ label: string; value: ReactNode }> =
    destination === 'BANK_ACCOUNT_KSA'
      ? [
          {
            label: t('payrollDetails.field.iban'),
            value: details.has_iban ? (
              <span className="inline-flex flex-wrap items-center gap-2">
                {details.iban_masked ? (
                  <RevealNumber employeeId={employeeId} field="IBAN" value={details.iban_masked} mayReveal={mayReveal} />
                ) : (
                  t('payrollDetails.ibanOnFile')
                )}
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
        ? [
            {
              label: t('payrollDetails.field.payroll_card_number'),
              value: (
                <RevealNumber employeeId={employeeId} field="PAYROLL_CARD_NUMBER" value={details.payroll_card_number_masked} mayReveal={mayReveal} />
              ),
            },
          ]
        : destination === 'FOREIGN_BANK_ACCOUNT'
          ? [
              {
                label: t('payrollDetails.field.foreign_account'),
                value: <RevealNumber employeeId={employeeId} field="FOREIGN_ACCOUNT" value={details.foreign_account_masked} mayReveal={mayReveal} />,
              },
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
          ...gosiRows,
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
  const money = useMoney();
  const dropped = droppedNumber(details, destination);
  // The sealed number of the chosen destination still on file (same destination as saved): keep it, or remove it.
  const sealedHere = destination === 'PAYROLL_CARD' ? 'payroll_card_number' : destination === 'FOREIGN_BANK_ACCOUNT' ? 'foreign_account' : null;
  const onFile = sealedHere && details.salary_destination === destination ? lastFour(details, sealedHere) : null;
  const parts = gosiParts(values);
  const anyPart = Boolean(values.gosi_registered_basic.trim() || values.gosi_registered_housing.trim() || values.gosi_registered_commission.trim());
  const wageHint = useId();
  const clearing = Boolean(onFile && sealedHere && values.clear_number && !values[sealedHere].trim());
  // A total from before the split goes on save when its date is emptied (u840-1).
  const legacyDropped = values.legacy_total !== null && !anyPart && !values.gosi_registered_wage_on.trim();

  function set(field: ValueField, value: string) {
    setValues((prev) => ({ ...prev, [field]: value }));
    if (errors[field]) setErrors((prev) => ({ ...prev, [field]: undefined }));
  }

  async function submit(): Promise<boolean> {
    setFailure(null);
    const found = validateDetails(values);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const outcome = await callApi(() => save(client, employeeId, toDetailsInput(values)));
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

  const withKeep = (hint: string) => (onFile ? `${hint} ${t('payrollDetails.hint.keepNumber', { last4: onFile })}` : hint);

  const text = (
    field: ValueField,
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
      {shown.includes('payroll_card_number') ? text('payroll_card_number', { hint: withKeep(t('payrollDetails.hint.card')), inputMode: 'numeric' }) : null}
      {shown.includes('foreign_account') ? text('foreign_account', { hint: withKeep(t('payrollDetails.hint.foreignAccount')) }) : null}
      {onFile && sealedHere ? (
        <label className="flex min-h-(--control-height) items-center gap-2 text-sm">
          <input
            type="checkbox"
            name="clear_number"
            className="size-4 accent-primary"
            checked={clearing}
            disabled={Boolean(values[sealedHere].trim())}
            onChange={(event) => {
              const checked = event.target.checked;
              setValues((prev) => ({ ...prev, clear_number: checked }));
            }}
          />
          {t(sealedHere === 'payroll_card_number' ? 'payrollDetails.clearCard' : 'payrollDetails.clearForeign', { last4: onFile })}
        </label>
      ) : null}
      {clearing ? <p className="text-sm text-muted-foreground">{t('payrollDetails.clearNumberEffect')}</p> : null}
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
        <fieldset className="flex flex-col gap-4" aria-describedby={wageHint}>
          <legend className="mb-1 text-sm font-medium">{t('payrollDetails.gosiWage')}</legend>
          <p id={wageHint} className="text-sm text-muted-foreground">
            {t('payrollDetails.hint.wage')}
          </p>
          <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
            {text('gosi_registered_basic', { inputMode: 'decimal' })}
            {text('gosi_registered_housing', { inputMode: 'decimal' })}
            {text('gosi_registered_commission', { hint: t('payrollDetails.hint.commission'), inputMode: 'decimal' })}
          </div>
          <p className="text-sm" aria-live="polite" data-gosi-total>
            {parts.total !== null ? t('payrollDetails.total', { total: money(parts.total) }) : null}
          </p>
        </fieldset>
        {values.legacy_total !== null && !anyPart ? (
          legacyDropped ? (
            <div data-legacy-drop>
              <InlineMessage tone="warning">{t('payrollDetails.legacyDrop', { total: money(values.legacy_total) })}</InlineMessage>
            </div>
          ) : (
            <InlineMessage tone="info">{t('payrollDetails.legacyTotal', { total: money(values.legacy_total) })}</InlineMessage>
          )
        ) : null}
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">{text('gosi_registered_wage_on', { type: 'date' })}</div>
      </fieldset>
    </FormDialog>
  );
}
