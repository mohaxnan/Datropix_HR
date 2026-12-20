import { type ReactNode, useState } from 'react';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { jobApi } from './job/jobApi';
import { type EmployeeFilters, rangeProblem } from './listModel';
import { ManagerSelect } from './ManagerSelect';
import { NationalitySelect } from './NationalitySelect';
import { useBilingual } from './peopleUi';
import type { usePeopleLookups } from './usePeopleLookups';
import { usePeopleTranslation } from './usePeopleTranslation';

/** The filters of the employee list that stand behind "more filters" (T-0210). Their lists load when it opens. */
export function MoreEmployeeFilters({
  filters,
  lookups,
  onChange,
  children,
}: {
  filters: EmployeeFilters;
  lookups: ReturnType<typeof usePeopleLookups>;
  onChange: (change: Partial<EmployeeFilters>) => void;
  /** More filters of the same panel (the conditions on the company's own fields, T-0238). */
  children?: ReactNode;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const { state: places } = useApiLoad(() => jobApi.listWorkLocations(client), [client]);
  const locations = places.status === 'ready' ? places.data.items : [];
  return (
    <div className="grid grid-cols-1 gap-3 rounded-card border border-border bg-card p-4 sm:grid-cols-2 lg:grid-cols-3">
      <Field label={t('list.col.POSITION')}>
        {(control) => (
          <Select {...control} value={filters.position_id} onChange={({ target }) => onChange({ position_id: target.value })}>
            <option value="">{t('list.all')}</option>
            {lookups.positions.map((position) => (
              <option key={position.id} value={position.id}>
                {pick(position.title_ar, position.title_en)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      <ManagerSelect
        label={t('list.reportsTo')}
        emptyLabel={t('list.all')}
        value={filters.manager_id}
        onChange={(manager_id) => onChange({ manager_id })}
      />
      {/* A company that uses no work locations has nothing to choose here. */}
      {locations.length > 0 || filters.work_location_id ? (
        <Field label={t('list.col.WORK_LOCATION')}>
          {(control) => (
            <Select {...control} value={filters.work_location_id} onChange={({ target }) => onChange({ work_location_id: target.value })}>
              <option value="">{t('list.all')}</option>
              {locations.map((place) => (
                <option key={place.id} value={place.id}>
                  {pick(place.name_ar, place.name_en)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      ) : null}
      <Field label={t('list.col.NATIONALITY')}>
        {(control) => (
          <NationalitySelect {...control} emptyLabel={t('list.all')} value={filters.nationality} onChange={({ target }) => onChange({ nationality: target.value })} />
        )}
      </Field>
      <ContractEndFilter from={filters.contract_end_from} to={filters.contract_end_to} onChange={onChange} />
      {children}
    </div>
  );
}

/** Two days that are only asked for when they make sense together. */
function ContractEndFilter({ from, to, onChange }: { from: string; to: string; onChange: (change: Partial<EmployeeFilters>) => void }) {
  const { t } = usePeopleTranslation();
  const [typed, setTyped] = useState({ from, to });
  const problem = rangeProblem(typed.from, typed.to);
  function set(change: Partial<typeof typed>) {
    const next = { ...typed, ...change };
    setTyped(next);
    if (!rangeProblem(next.from, next.to) && (next.from !== from || next.to !== to)) {
      onChange({ contract_end_from: next.from, contract_end_to: next.to });
    }
  }
  return (
    <fieldset className="sm:col-span-2 lg:col-span-1">
      <legend className="mb-1.5 text-sm font-medium">{t('list.contractEnd')}</legend>
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <Field label={t('list.from')}>
          {(control) => <Input {...control} type="date" value={typed.from} onChange={({ target }) => set({ from: target.value })} />}
        </Field>
        <Field label={t('list.to')} error={problem === 'reversed' ? t('list.reversed') : undefined}>
          {(control) => <Input {...control} type="date" value={typed.to} onChange={({ target }) => set({ to: target.value })} />}
        </Field>
      </div>
      <p className="mt-1.5 text-xs text-muted-foreground">{t('list.contractEndHint')}</p>
    </fieldset>
  );
}
