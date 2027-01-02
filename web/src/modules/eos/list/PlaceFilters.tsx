import { Field, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { usePick } from '@/modules/approvals/approvalsUi';
import { jobApi } from '@/modules/people/job/jobApi';
import { usePeopleLookups } from '@/modules/people/usePeopleLookups';
import { useEosTranslation } from '../useEosTranslation';

export interface Places {
  entity: string;
  unit: string;
  position: string;
  location: string;
}

/** Where somebody works: company, department, job, place. A list the reader may not see, or that is empty, is not offered. */
export function PlaceFilters({ value, onChange }: { value: Places; onChange: (next: Partial<Places>) => void }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const pick = usePick();
  const lookups = usePeopleLookups();
  const places = useApiLoad(() => jobApi.listWorkLocations(client), [client]);
  const locations = places.state.status === 'ready' ? places.state.data.items : [];
  const entities = lookups.entities.map((one) => [one.id, pick(one.name_ar, one.name_en)] as const);
  const choice = (key: keyof Places, options: ReadonlyArray<readonly [string, string]>, hint?: string) =>
    options.length === 0 && !value[key] ? null : (
      <Field label={t(`list.by.${key}`)} hint={hint}>
        {(control) => (
          <Select {...control} name={key} value={value[key]} onChange={(event) => onChange({ [key]: event.target.value })}>
            <option value="">{t('exit.filter.all')}</option>
            {options.map(([id, text]) => (
              <option key={id} value={id}>
                {text}
              </option>
            ))}
          </Select>
        )}
      </Field>
    );
  return (
    <>
      {entities.length > 1 || value.entity ? choice('entity', entities) : null}
      {choice('unit', lookups.units.map((one) => [one.id, pick(one.name_ar, one.name_en ?? '')]), t('list.unitHint'))}
      {choice('position', lookups.positions.map((one) => [one.id, pick(one.title_ar, one.title_en ?? '')]))}
      {choice('location', locations.map((one) => [one.id, pick(one.name_ar, one.name_en ?? '')]))}
    </>
  );
}
