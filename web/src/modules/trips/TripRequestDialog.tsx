import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi, isUnsure, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { CheckboxField, FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import type { DirectoryEmployee } from '@/modules/people/employeeDirectory';
import { EmployeeSelect, useEmployeeDirectory } from '@/modules/time/timeUi';
import { TripTermsList } from './TripParts';
import { ALLOWANCES, FIELD_OF, TEXT, type TripErrors, type TripField, type TripValues, checkTrip, chosenOf, emptyTrip, formMoved, inputOf, isSame, readRefusal } from './tripModel';
import type { Trip, TripForm } from './tripTypes';
import { tripsApi } from './tripsApi';
import { useTripsTranslation } from './useTripsTranslation';

const NOTHING: ClientResult<null> = { data: null, response: new Response() };

/**
 * Ask for a business trip (T-0270): why, when, to which city, and which of the three allowances. What the policy says of the city
 * is shown as it is written there, for who may see it; without a policy, or for a city it does not have, HR types the amount. `onBehalf`: for somebody else, `employee` when he was
 * chosen before.
 */
export function TripRequestDialog({
  onBehalf,
  ownId,
  employee,
  onClose,
  onDoubt,
  onSubmitted,
}: {
  onBehalf: boolean;
  /** The reader himself, for his own trip. */
  ownId?: string;
  employee?: Pick<DirectoryEmployee, 'id' | 'full_name_ar' | 'full_name_en'>;
  onClose: () => void;
  /** It is closed without knowing whether the request is there: the list is read again. */
  onDoubt: () => void;
  onSubmitted: (trip: Trip) => void;
}) {
  const { t } = useTripsTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const dates = useDateFormatters();
  const pick = usePick();
  const [chosen, setChosen] = useState(employee?.id ?? '');
  const [values, setValues] = useState<TripValues>(emptyTrip);
  const [errors, setErrors] = useState<TripErrors>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [doubt, setDoubt] = useState(false);
  const [saving, setSaving] = useState(false);
  const askedFor = onBehalf ? chosen : undefined;
  const ready = !onBehalf || chosen !== '';
  const load = useApiLoad<TripForm | null>(() => (ready ? tripsApi.form(client, askedFor) : Promise.resolve(NOTHING)), [client, ready, askedFor]);
  // For one render after another employee was chosen the hook still holds the form of the one before.
  const form = load.state.status === 'ready' && (!onBehalf || load.state.data?.employee.id === chosen) ? load.state.data : null;
  /** Trips are off for his pay group: said before anything is filled in. */
  const stopped = form?.stopped === true;
  const noPolicy = form !== null && !stopped && form.policy === null;
  const noCity = form !== null && !stopped && form.destinations.length === 0;
  const choice = form?.destinations.find(({ city }) => city.id === values.city_id) ?? null;
  const place = choice?.destination ?? null;
  const groups = ([['inPolicy', true], ['others', false]] as const).map(([key, mine]) => ({ key, cities: (form?.destinations ?? []).filter(({ in_policy }) => in_policy === mine) })).filter(({ cities }) => cities.length > 0);

  function set(change: Partial<TripValues>, ...fields: TripField[]) {
    setValues((prev) => ({ ...prev, ...change }));
    setErrors((prev) => ({ ...prev, ...Object.fromEntries(fields.map((field) => [field, undefined])) }));
  }

  async function submit(): Promise<boolean> {
    setFailure(null);
    const found: TripErrors = { ...checkTrip(values, today), ...(ready ? {} : { employee_id: 'form.required' }) };
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    if (!form) return false;
    const input = inputOf(values, askedFor);
    setSaving(true);
    const outcome = await callApi(() => tripsApi.submit(client, input));
    // No answer, or "there is one on these days already" after such a try: the list tells whether it is that one.
    const unsure = !outcome.ok && isUnsure(outcome.failure);
    const overlaps = !outcome.ok && outcome.failure.details.some(({ code }) => code === 'TRIP_OVERLAPS');
    const who = askedFor ?? ownId;
    const there = who && (unsure || (doubt && overlaps)) ? await callApi(() => tripsApi.list(client, { employee_id: who, status: 'PENDING' })) : null;
    setSaving(false);
    const sent = outcome.ok ? outcome.data : there?.ok ? there.data.items.find((trip) => isSame(trip, input)) : undefined;
    if (sent) {
      onSubmitted(sent);
      return false;
    }
    if (outcome.ok) return false;
    setDoubt(unsure && !there?.ok);
    const refused = readRefusal(outcome.failure.details);
    setErrors(refused);
    if (formMoved(refused)) load.reload();
    if (Object.keys(refused).length > 0) return true;
    setFailure(outcome.failure);
    return false;
  }

  const error = (field: TripField) => (errors[field] ? t(errors[field], TEXT) : undefined);
  const name = employee ? pick(employee.full_name_ar, employee.full_name_en) : null;

  return (
    <FormDialog
      title={name ? t('form.titleFor', { name }) : t(onBehalf ? 'form.titleOther' : 'form.title')}
      description={t('form.about')}
      saving={saving}
      failure={doubt ? null : failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={() => {
        if (doubt) onDoubt();
        onClose();
      }}
      onSubmit={submit}
      submitLabel={t('form.submit')}
      submitDisabled={ready && (stopped || !form?.destinations.length)}
      stickyActions
    >
      {doubt ? (
        <InlineMessage tone="warning" role="alert">
          {t('form.doubt')}
        </InlineMessage>
      ) : null}
      {onBehalf && !employee ? (
        <EmployeeField
          value={chosen}
          error={error('employee_id')}
          onChange={(id) => {
            setChosen(id);
            // The cities are those of his policy.
            set({ city_id: '' }, 'employee_id', 'city_id');
          }}
        />
      ) : errors.employee_id && !stopped ? (
        <InlineMessage tone="danger" role="alert">
          {error('employee_id')}
        </InlineMessage>
      ) : null}
      {ready && load.state.status === 'loading' ? <p className="text-sm text-muted-foreground">{t('form.reading')}</p> : null}
      {ready && load.state.status === 'failed' ? (
        <InlineMessage tone="warning" role="alert">
          <p>{t(load.state.failure.kind === 'denied' ? 'form.denied' : 'form.readFailed')}</p>
          {load.state.failure.kind === 'denied' ? null : (
            <Button type="button" size="sm" variant="outline" className="mt-2 text-foreground" onClick={load.reload}>
              {t('retry')}
            </Button>
          )}
        </InlineMessage>
      ) : null}
      {stopped || noCity ? (
        <InlineMessage tone="warning" role="alert">
          {t(stopped ? (onBehalf ? 'form.stoppedOther' : 'form.stopped') : 'form.noCity')}
        </InlineMessage>
      ) : null}
      <Field label={t('form.purpose')} required hint={t('form.textHint', TEXT)} error={error('purpose')}>
        {(control) => <Input {...control} name="purpose" autoComplete="off" maxLength={TEXT.max} value={values.purpose} onChange={(event) => set({ purpose: event.target.value }, 'purpose')} />}
      </Field>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <Field label={t('form.first')} required hint={values.first_day && !errors.first_day ? dates.civil(values.first_day) : undefined} error={error('first_day')}>
          {(control) => (
            <Input
              {...control}
              type="date"
              dir="ltr"
              name="first_day"
              value={values.first_day}
              onChange={(event) => {
                const first = event.target.value;
                set({ first_day: first, ...(first && (!values.last_day || values.last_day < first) ? { last_day: first } : {}) }, 'first_day', 'last_day');
              }}
            />
          )}
        </Field>
        <Field label={t('form.last')} required hint={values.last_day && !errors.last_day ? dates.civil(values.last_day) : undefined} error={error('last_day')}>
          {(control) => <Input {...control} type="date" dir="ltr" name="last_day" min={values.first_day || undefined} value={values.last_day} onChange={(event) => set({ last_day: event.target.value }, 'last_day')} />}
        </Field>
      </div>
      <Field label={t('form.city')} required hint={form?.policy && form.destinations.some(({ in_policy }) => in_policy) ? t('form.cityHint', { name: form.policy.name }) : ready ? undefined : t('form.employeeFirst')} error={error('city_id')}>
        {(control) => (
          <Select {...control} name="city_id" disabled={!form?.destinations.length} value={values.city_id} onChange={(event) => set({ city_id: event.target.value }, 'city_id')}>
            <option value="">{t('form.chooseCity')}</option>
            {groups.map(({ key, cities }) => {
              const options = cities.map(({ city }) => (
                <option key={city.id} value={city.id}>
                  {city.name}
                </option>
              ));
              return groups.length > 1 ? (
                <optgroup key={key} label={t(`form.${key}`)}>
                  {options}
                </optgroup>
              ) : (
                options
              );
            })}
          </Select>
        )}
      </Field>
      <fieldset className="flex flex-col gap-1">
        <legend className="mb-1 text-sm font-medium">{t('form.allowances')}</legend>
        <div className="flex flex-wrap gap-x-6">
          {ALLOWANCES.map((one) => (
            <CheckboxField
              key={one}
              name={FIELD_OF[one]}
              label={t(`allowance.${one}`)}
              checked={values.allowances[FIELD_OF[one]]}
              onChange={(on) => set({ allowances: { ...values.allowances, [FIELD_OF[one]]: on } })}
            />
          ))}
        </div>
        {chosenOf(values.allowances).length === 0 ? <p className="text-xs text-muted-foreground">{t('form.noAllowance')}</p> : null}
      </fieldset>
      {form?.policy && form.stay_basis && place ? <TripTermsList terms={{ policy: form.policy, stay_basis: form.stay_basis, destination: place }} /> : null}
      {noPolicy || choice?.in_policy === false ? (
        <InlineMessage tone="info" role="status">
          {t(noPolicy ? (onBehalf ? 'form.noPolicyOther' : 'form.noPolicy') : 'form.cityOutside')}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}

function EmployeeField({ value, error, onChange }: { value: string; error: string | undefined; onChange: (id: string) => void }) {
  const { t } = useTripsTranslation();
  const { people, list, truncated } = useEmployeeDirectory({ activeOnly: true });
  return (
    <>
      <Field label={t('col.employee')} required hint={truncated ? t('form.manyPeople') : undefined} error={error}>
        {(control) => <EmployeeSelect control={control} employees={list} value={value} onChange={onChange} placeholder={t(people.state.status === 'loading' ? 'form.reading' : 'form.chooseEmployee')} />}
      </Field>
      {people.state.status === 'failed' ? (
        <InlineMessage tone="warning" role="alert">
          <p>{t('form.peopleFailed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2 text-foreground" onClick={people.reload}>
            {t('retry')}
          </Button>
        </InlineMessage>
      ) : null}
    </>
  );
}
