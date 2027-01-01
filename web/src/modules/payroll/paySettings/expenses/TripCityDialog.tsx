import { useState } from 'react';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { nameKey, nameProblem } from '../../entryName';
import { payrollApi } from '../../payrollApi';
import type { TripCity } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { cleanName, isUnsure, says } from '../items/itemChanges';
import { MAX_TRIP_NAME } from './tripPolicy';

/**
 * A new city for the list of the company. One that is there already, because somebody added it meanwhile or an answer was lost, is
 * taken as the new one; only a city this policy has already is refused.
 */
export function TripCityDialog({
  cities,
  used,
  onCities,
  onAdded,
  onClose,
}: {
  cities: readonly TripCity[];
  /** The cities the policy has already. */
  used: ReadonlySet<string>;
  /** The list as it is now. */
  onCities: (cities: readonly TripCity[]) => void;
  onAdded: (city: TripCity) => void;
  onClose: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const [name, setName] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  /** true = something is wrong with the name. */
  function take(list: readonly TripCity[]): boolean | null {
    const there = list.find((city) => nameKey(city.name) === nameKey(name));
    if (!there) return null;
    if (used.has(there.id)) {
      setError('paySettings.expenses.trip.city.used');
      return true;
    }
    onAdded(there);
    return false;
  }

  async function submit(): Promise<boolean> {
    setFailure(null);
    setNotice(null);
    const problem = nameProblem(name, MAX_TRIP_NAME);
    setError(problem);
    if (problem) return true;
    const before = take(cities);
    if (before !== null) return before;
    setSaving(true);
    const outcome = await callApi(() => payrollApi.addTripCity(client, cleanName(name)));
    const unsure = !outcome.ok && isUnsure(outcome.failure);
    const now = !outcome.ok && (unsure || says(outcome.failure, 'NAME_TAKEN')) ? await callApi(() => payrollApi.tripCities(client)) : null;
    setSaving(false);
    if (outcome.ok) {
      onCities([...cities, outcome.data].toSorted((a, b) => a.name.localeCompare(b.name)));
      onAdded(outcome.data);
      return false;
    }
    if (now?.ok) {
      onCities(now.data.items);
      const taken = take(now.data.items);
      if (taken !== null) return taken;
    }
    if (unsure) setNotice(t(`paySettings.items.lost.${now?.ok ? 'notSaved' : 'unknown'}`));
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog title={t('paySettings.expenses.trip.city.title')} description={t('paySettings.expenses.trip.city.about')} saving={saving} failure={failure} hasErrors={false} onClose={onClose} onSubmit={submit}>
      {notice ? (
        <InlineMessage tone="warning" role="alert">
          {notice}
        </InlineMessage>
      ) : null}
      <Field label={t('paySettings.expenses.trip.city.name')} required error={error ? t(error) : undefined}>
        {(control) => (
          <Input
            {...control}
            name="city-name"
            autoComplete="off"
            value={name}
            disabled={saving}
            onChange={({ target }) => {
              setName(target.value);
              setError(null);
            }}
          />
        )}
      </Field>
    </FormDialog>
  );
}
