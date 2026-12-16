import type { ReactNode } from 'react';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { peopleApi } from './peopleApi';
import { useBilingual } from './peopleUi';
import { usePeopleSearch } from './usePeopleSearch';
import { usePeopleTranslation } from './usePeopleTranslation';

/** Chooses one active employee as a manager; a company with many people gets a search box above it. */
export function ManagerSelect({
  label,
  emptyLabel,
  value,
  error,
  name,
  onChange,
}: {
  label: ReactNode;
  /** What no choice means ("All" in a filter, "None" in a form). */
  emptyLabel: string;
  value: string;
  error?: ReactNode;
  name?: string;
  onChange: (id: string) => void;
}) {
  const { t } = usePeopleTranslation();
  const search = usePeopleSearch();
  const listed = search.options.some((option) => option.value === value);
  return (
    <div className="flex flex-col gap-2">
      {search.many ? (
        <Field label={t('job.change.findManager')} hint={search.truncated ? t('job.change.tooMany') : undefined}>
          {(control) => (
            <Input {...control} type="search" autoComplete="off" value={search.typed} onChange={(event) => search.setTyped(event.target.value)} />
          )}
        </Field>
      ) : null}
      <Field label={label} error={error}>
        {(control) => (
          <Select {...control} name={name} value={value} onChange={({ target }) => onChange(target.value)}>
            <option value="">{emptyLabel}</option>
            {/* From a link, chosen before another search, or somebody who has left: his name by itself. */}
            {value && !listed ? <ChosenManager key={value} id={value} /> : null}
            {search.options.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </Select>
        )}
      </Field>
    </div>
  );
}

function ChosenManager({ id }: { id: string }) {
  return (
    <option value={id}>
      <ManagerName id={id} />
    </option>
  );
}

/** Name and number of one employee, read by his id. */
export function ManagerName({ id }: { id: string }) {
  const client = useApiClient();
  const { pick } = useBilingual();
  const { state } = useApiLoad(() => peopleApi.getEmployee(client, id), [client, id]);
  return state.status === 'ready' ? `${pick(state.data.full_name_ar, state.data.full_name_en)} (${state.data.employee_code})` : '…';
}
