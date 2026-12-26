import { type ReactNode, useState } from 'react';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useAreas } from './catalogues/useAreas';
import { useCatalogues } from './catalogues/useCatalogues';
import type { GroupSummary } from './groups/groupsApi';
import { jobApi } from './job/jobApi';
import {
  CONTRACT_TYPES,
  DEFAULT_WITHIN_DAYS,
  DOCUMENT_EXPIRIES,
  EXPIRY_DOCUMENTS,
  type EmployeeFilters,
  PAYMENT_DETAILS,
  USER_ACCOUNTS,
  isWithinDays,
  rangeProblem,
} from './listModel';
import { ManagerSelect } from './ManagerSelect';
import { NationalitySelect } from './NationalitySelect';
import { EMPLOYEE_STATUSES } from './peopleTypes';
import { useBilingual } from './peopleUi';
import type { usePeopleLookups } from './usePeopleLookups';
import { usePeopleTranslation } from './usePeopleTranslation';

type Change = (change: Partial<EmployeeFilters>) => void;

/** The filters of the employee list that stand behind "more filters" (T-0210, T-0243). Their lists load when it opens. */
export function MoreEmployeeFilters({
  filters,
  lookups,
  groups,
  onChange,
  children,
}: {
  filters: EmployeeFilters;
  lookups: ReturnType<typeof usePeopleLookups>;
  /** The company's groups; null = the reader may not list them (not company-wide), so no group filter. */
  groups: readonly GroupSummary[] | null;
  onChange: Change;
  /** More filters of the same panel (the conditions on the company's own fields, T-0238). */
  children?: ReactNode;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const { state: places } = useApiLoad(() => jobApi.listWorkLocations(client), [client]);
  const offLabel = (name: string, active: boolean) => (active ? name : t('catalogue.offOption', { name }));
  const locations = places.status === 'ready' ? places.data.items : [];
  const catalogues = useCatalogues();
  const areas = useAreas();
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
      {/* Every value, switched off too: people keep a switched-off value on their files. */}
      {catalogues.units.length > 0 || filters.business_unit_id ? (
        <Choice label={t('list.col.BUSINESS_UNIT')} value={filters.business_unit_id} onChange={(business_unit_id) => onChange({ business_unit_id })}>
          {catalogues.units.map((unit) => [unit.id, offLabel(pick(unit.name_ar, unit.name_en), unit.active)])}
        </Choice>
      ) : null}
      {catalogues.grades.length > 0 || filters.grade_id ? (
        <Choice label={t('list.col.GRADE')} value={filters.grade_id} onChange={(grade_id) => onChange({ grade_id })}>
          {catalogues.grades.map((grade) => [grade.id, offLabel(pick(grade.name_ar, grade.name_en), grade.active)])}
        </Choice>
      ) : null}
      {areas.items.length > 0 || filters.area_id ? (
        <Choice label={t('list.col.AREA')} value={filters.area_id} onChange={(area_id) => onChange({ area_id })}>
          {areas.items.map((area) => [area.id, offLabel(pick(area.name_ar, area.name_en), area.active)])}
        </Choice>
      ) : null}
      <Field label={t('list.col.NATIONALITY')}>
        {(control) => (
          <NationalitySelect {...control} emptyLabel={t('list.all')} value={filters.nationality} onChange={({ target }) => onChange({ nationality: target.value })} />
        )}
      </Field>
      <DateRange
        legend={t('list.contractEnd')}
        hint={t('list.contractEndHint')}
        from={filters.contract_end_from}
        to={filters.contract_end_to}
        onChange={(contract_end_from, contract_end_to) => onChange({ contract_end_from, contract_end_to })}
      />
      <Choice label={t('list.fileStatus')} hint={t('list.fileStatusHint')} value={filters.status} onChange={(status) => onChange({ status })}>
        {EMPLOYEE_STATUSES.map((status) => [status, t(`status.${status}`)])}
      </Choice>
      <DocumentsFilter filters={filters} onChange={onChange} />
      <Choice label={t('list.filter.payment.label')} value={filters.payment_details} onChange={(value) => onChange({ payment_details: value as EmployeeFilters['payment_details'] })}>
        {PAYMENT_DETAILS.map((value) => [value, t(`list.filter.payment.${value}`)])}
      </Choice>
      <Choice label={t('list.filter.contractType')} value={filters.contract_type} onChange={(contract_type) => onChange({ contract_type })}>
        {CONTRACT_TYPES.map((value) => [value, t(`contractType.${value}`)])}
      </Choice>
      <DateRange
        legend={t('list.filter.hireDate')}
        from={filters.hire_date_from}
        to={filters.hire_date_to}
        onChange={(hire_date_from, hire_date_to) => onChange({ hire_date_from, hire_date_to })}
      />
      {groups ? (
        <Choice label={t('list.filter.group')} hint={t('list.filter.groupHint')} value={filters.group_id} onChange={(group_id) => onChange({ group_id })}>
          {groups.map((group) => [
            group.id,
            group.member_count === null || group.member_count === undefined
              ? pick(group.name_ar, group.name_en)
              : t('list.filter.groupOption', { name: pick(group.name_ar, group.name_en), count: group.member_count }),
          ])}
        </Choice>
      ) : null}
      <Choice label={t('list.filter.account.label')} value={filters.user_account} onChange={(value) => onChange({ user_account: value as EmployeeFilters['user_account'] })}>
        {USER_ACCOUNTS.map((value) => [value, t(`list.filter.account.${value}`)])}
      </Choice>
      {children}
    </div>
  );
}

/** A select of fixed choices with «الكل» first. */
function Choice({
  label,
  hint,
  value,
  onChange,
  children,
}: {
  label: string;
  hint?: string;
  value: string;
  onChange: (value: string) => void;
  children: ReadonlyArray<readonly [string, string]>;
}) {
  const { t } = usePeopleTranslation();
  return (
    <Field label={label} hint={hint}>
      {(control) => (
        <Select {...control} value={value} onChange={({ target }) => onChange(target.value)}>
          <option value="">{t('list.all')}</option>
          {children.map(([key, text]) => (
            <option key={key} value={key}>
              {text}
            </option>
          ))}
        </Select>
      )}
    </Field>
  );
}

/** Expired / expiring documents; which document and the window appear once a choice is made. */
function DocumentsFilter({ filters, onChange }: { filters: EmployeeFilters; onChange: Change }) {
  const { t } = usePeopleTranslation();
  const [days, setDays] = useState(filters.expiry_within_days || String(DEFAULT_WITHIN_DAYS));
  const daysWrong = days !== '' && !isWithinDays(days);
  return (
    <div className="flex flex-col gap-3 sm:col-span-2 lg:col-span-1">
      <Choice
        label={t('list.filter.documents.label')}
        value={filters.document_expiry}
        onChange={(value) => onChange(value ? { document_expiry: value as EmployeeFilters['document_expiry'] } : { document_expiry: '', expiry_document: '', expiry_within_days: '' })}
      >
        {DOCUMENT_EXPIRIES.map((value) => [value, t(`list.filter.documents.${value}`)])}
      </Choice>
      {filters.document_expiry ? (
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field label={t('list.filter.whichDocument.label')}>
            {(control) => (
              <Select {...control} value={filters.expiry_document} onChange={({ target }) => onChange({ expiry_document: target.value as EmployeeFilters['expiry_document'] })}>
                <option value="">{t('list.filter.whichDocument.ANY')}</option>
                {EXPIRY_DOCUMENTS.map((value) => (
                  <option key={value} value={value}>
                    {t(`list.filter.whichDocument.${value}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('list.filter.withinDays')} error={daysWrong ? t('list.filter.withinDaysRange') : undefined}>
            {(control) => (
              <Input
                {...control}
                type="number"
                inputMode="numeric"
                min={1}
                max={365}
                value={days}
                onChange={({ target }) => {
                  setDays(target.value);
                  // Only a valid window is asked for; the default needs no parameter.
                  if (isWithinDays(target.value)) onChange({ expiry_within_days: Number(target.value) === DEFAULT_WITHIN_DAYS ? '' : String(Number(target.value)) });
                }}
              />
            )}
          </Field>
        </div>
      ) : null}
    </div>
  );
}

/** Two days that are only asked for when they make sense together. */
function DateRange({
  legend,
  hint,
  from,
  to,
  onChange,
}: {
  legend: string;
  hint?: string;
  from: string;
  to: string;
  onChange: (from: string, to: string) => void;
}) {
  const { t } = usePeopleTranslation();
  const [typed, setTyped] = useState({ from, to });
  const problem = rangeProblem(typed.from, typed.to);
  function set(change: Partial<typeof typed>) {
    const next = { ...typed, ...change };
    setTyped(next);
    if (!rangeProblem(next.from, next.to) && (next.from !== from || next.to !== to)) onChange(next.from, next.to);
  }
  return (
    <fieldset className="sm:col-span-2 lg:col-span-1">
      <legend className="mb-1.5 text-sm font-medium">{legend}</legend>
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <Field label={t('list.from')}>
          {(control) => <Input {...control} type="date" value={typed.from} onChange={({ target }) => set({ from: target.value })} />}
        </Field>
        <Field label={t('list.to')} error={problem === 'reversed' ? t('list.reversed') : undefined}>
          {(control) => <Input {...control} type="date" value={typed.to} onChange={({ target }) => set({ to: target.value })} />}
        </Field>
      </div>
      {hint ? <p className="mt-1.5 text-xs text-muted-foreground">{hint}</p> : null}
    </fieldset>
  );
}
