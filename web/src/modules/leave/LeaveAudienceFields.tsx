import { XIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, useApiLoad } from '@/lib/apiResult';
import { shortRef } from '@/modules/approvals/approvalsForms';
import { approvalsApi } from '@/modules/approvals/approvalsApi';
import { usePersonLabel, usePick } from '@/modules/approvals/approvalsUi';
import { useDirectory } from '@/modules/approvals/pickers';
import { useApprovalsTranslation } from '@/modules/approvals/useApprovalsTranslation';
import { useVisibleEmployees } from '@/modules/people/employeeDirectory';
import { groupsApi } from '@/modules/people/groups/groupsApi';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import type { AudienceValues } from './leaveTypesModel';

/** The most groups one audience may name (contract `Audience.group_ids`). */
const MAX_AUDIENCE_GROUPS = 20;

type ListKey = 'legal_entity_ids' | 'org_unit_ids' | 'role_codes' | 'group_ids';

/**
 * Who may ask for a company leave type (T-0248 R11): every active employee, or the request designer's rules (legal
 * entity, unit, service, role, group, always / never these people). Same words as the designer's «من يقدّم» tab.
 * HR only: the leave types list never shows these names to anybody else.
 */
export function LeaveAudienceFields({
  value,
  onChange,
  monthsError,
  failure,
  legend,
  allLabel,
  fieldPrefix = 'audience',
  name = 'leave_audience_mode',
}: {
  value: AudienceValues;
  onChange: (value: AudienceValues) => void;
  monthsError?: string;
  /** The last save failure: `<fieldPrefix>.<field>` refusals are shown here. */
  failure: ApiFailure | null;
  /** Replaces «من يقدّم» where the rules choose something else (T-0252: who gets the upgrade). */
  legend?: string;
  /** Replaces «كل الموظفين النشطين». */
  allLabel?: string;
  /** Where the server reports this audience's refusals (`upgrade.audience` for an entitlement upgrade). */
  fieldPrefix?: string;
  /** The radio group's name (unique per form). */
  name?: string;
}) {
  const { t } = useApprovalsTranslation();
  const refused = (failure?.details ?? []).filter((detail) => detail.field.startsWith(fieldPrefix));
  const set = <K extends keyof AudienceValues>(key: K, next: AudienceValues[K]) => onChange({ ...value, [key]: next });

  return (
    <fieldset className="flex flex-col gap-3 rounded-card border border-border p-4">
      <legend className="px-1 text-sm font-semibold">
        {legend ?? t('rd.audience.label')}
      </legend>
      <div className="flex flex-col gap-1">
        {(['all', 'rules'] as const).map((mode) => (
          <label key={mode} className="flex min-h-(--control-height) items-center gap-2 text-sm">
            <input type="radio" name={name} className="size-4 accent-primary" checked={value.mode === mode} onChange={() => set('mode', mode)} />
            {mode === 'all' ? (allLabel ?? t('rd.audience.all')) : t('rd.audience.rules')}
          </label>
        ))}
      </div>
      {value.mode === 'rules' ? <AudienceRules value={value} onChange={onChange} monthsError={monthsError} /> : null}
      {refused.length > 0 ? (
        <p role="alert" className="text-xs font-medium text-danger-fg">
          {refused.every((detail) => detail.field === `${fieldPrefix}.min_service_months`) ? t('rd.audience.months_invalid') : t('rd.audience.group_invalid')}
        </p>
      ) : null}
    </fieldset>
  );
}

/** The rules (mounted only when chosen, so the lists are read only then). */
function AudienceRules({ value, onChange, monthsError }: { value: AudienceValues; onChange: (value: AudienceValues) => void; monthsError?: string }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const person = usePersonLabel();
  const entities = useApiLoad(() => approvalsApi.listLegalEntities(client), [client]);
  const units = useApiLoad(() => approvalsApi.listOrgUnits(client), [client]);
  const groups = useApiLoad(() => groupsApi.list(client), [client]);
  const { roles } = useDirectory();
  const employees = useVisibleEmployees({ activeOnly: true });
  const people = employees.state.status === 'ready' ? employees.state.data.items : [];
  const nameOf = (id: string) => {
    const found = people.find((employee) => employee.id === id);
    return found ? person(found) : shortRef(id);
  };
  const set = <K extends keyof AudienceValues>(key: K, next: AudienceValues[K]) => onChange({ ...value, [key]: next });
  const toggle = (key: ListKey, id: string, on: boolean) => set(key, on ? [...value[key], id] : value[key].filter((item) => item !== id));
  const box = (key: ListKey, id: string, label: string, disabled = false) => (
    <label key={id} className="flex min-h-(--control-height) items-center gap-2 text-sm">
      <input type="checkbox" className="size-4 accent-primary" disabled={disabled} checked={value[key].includes(id)} onChange={(e) => toggle(key, id, e.target.checked)} />
      {label}
    </label>
  );
  const loading = <p className="text-sm text-muted-foreground">{t('common.loadingMore')}</p>;
  const failed = <p className="text-sm text-muted-foreground">{t('rd.audience.list_failed')}</p>;
  const groupItems = groups.state.status === 'ready' ? groups.state.data.items : [];
  const groupsFull = value.group_ids.length >= MAX_AUDIENCE_GROUPS;

  return (
    <>
      <p className="text-sm text-muted-foreground">{t('rd.audience.and_note')}</p>
      <fieldset className="flex flex-col gap-1">
        <legend className="text-sm font-medium">{t('rd.audience.entity')}</legend>
        {entities.state.status === 'loading' ? loading : null}
        {entities.state.status === 'failed' ? failed : null}
        {entities.state.status === 'ready'
          ? entities.state.data.items.map((entity) => box('legal_entity_ids', entity.id, pick(entity.name_ar, entity.name_en)))
          : null}
      </fieldset>
      <fieldset className="flex flex-col gap-1">
        <legend className="text-sm font-medium">{t('rd.audience.unit')}</legend>
        {units.state.status === 'loading' ? loading : null}
        {units.state.status === 'failed' ? failed : null}
        {units.state.status === 'ready'
          ? units.state.data.items.map((unit) => box('org_unit_ids', unit.id, pick(unit.name_ar, unit.name_en)))
          : null}
      </fieldset>
      <Field className="max-w-60" label={t('rd.audience.tenure_label')} hint={t('rd.audience.tenure_hint')} error={monthsError}>
        {(control) => (
          <Input {...control} name="audience_min_service_months" inputMode="numeric" dir="ltr" value={value.min_service_months} onChange={(e) => set('min_service_months', e.target.value)} />
        )}
      </Field>
      <fieldset className="flex flex-col gap-1">
        <legend className="text-sm font-medium">{t('rd.audience.role')}</legend>
        {roles === undefined ? loading : null}
        {roles === null ? failed : null}
        {(roles ?? []).map((role) => box('role_codes', role.code, pick(role.name_ar, role.name_en)))}
      </fieldset>
      <fieldset className="flex flex-col gap-1">
        <legend className="text-sm font-medium">{t('rd.audience.group')}</legend>
        <p className="text-xs text-muted-foreground">{t('rd.audience.group_hint', { n: MAX_AUDIENCE_GROUPS })}</p>
        {groups.state.status === 'loading' ? loading : null}
        {groups.state.status === 'failed' ? failed : null}
        {groups.state.status === 'ready' && groupItems.length === 0 ? <p className="text-sm text-muted-foreground">{t('rd.audience.group_none')}</p> : null}
        {groupItems.map((group) => box('group_ids', group.id, pick(group.name_ar, group.name_en), groupsFull && !value.group_ids.includes(group.id)))}
        {groups.state.status === 'ready'
          ? value.group_ids
              .filter((id) => !groupItems.some((group) => group.id === id))
              .map((id) => (
                <label key={id} className="flex min-h-(--control-height) items-center gap-2 text-sm">
                  <input type="checkbox" className="size-4 accent-primary" checked onChange={() => toggle('group_ids', id, false)} />
                  {t('rd.audience.group_gone')}
                </label>
              ))
          : null}
        {groupsFull ? <p className="text-xs text-muted-foreground">{t('rd.audience.group_full', { n: MAX_AUDIENCE_GROUPS })}</p> : null}
        <Link href={PEOPLE_PATHS.groups} className="self-start text-sm underline underline-offset-4">
          {t('rd.audience.group_manage')}
        </Link>
      </fieldset>
      <PeopleList
        label={t('rd.audience.include')}
        hint={t('rd.audience.include_hint')}
        name="audience_include"
        ids={value.include}
        options={people.filter((employee) => !value.exclude.includes(employee.id))}
        nameOf={nameOf}
        onChange={(ids) => set('include', ids)}
      />
      <PeopleList
        label={t('rd.audience.exclude')}
        hint={t('rd.audience.exclude_hint')}
        name="audience_exclude"
        ids={value.exclude}
        options={people.filter((employee) => !value.include.includes(employee.id))}
        nameOf={nameOf}
        onChange={(ids) => set('exclude', ids)}
      />
    </>
  );
}

/** A list of chosen employees: «إضافة» from a picker and a remove button per person (as in the request designer). */
function PeopleList({
  label,
  hint,
  name,
  ids,
  options,
  nameOf,
  onChange,
}: {
  label: string;
  hint: string;
  name: string;
  ids: string[];
  options: ReadonlyArray<{ id: string; employee_code: string; full_name_ar: string; full_name_en: string }>;
  nameOf: (id: string) => string;
  onChange: (ids: string[]) => void;
}) {
  const { t } = useApprovalsTranslation();
  const person = usePersonLabel();
  const [choice, setChoice] = useState('');
  const free = options.filter((option) => !ids.includes(option.id));
  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="text-sm font-medium">{label}</legend>
      <p className="text-xs text-muted-foreground">{hint}</p>
      {ids.length > 0 ? (
        <ul className="flex flex-wrap gap-2">
          {ids.map((id) => (
            <li key={id} className="inline-flex items-center gap-1 rounded-badge border border-border bg-card ps-2 text-sm">
              {nameOf(id)}
              <Button type="button" size="icon" variant="ghost" aria-label={t('rd.audience.remove_person', { name: nameOf(id) })} onClick={() => onChange(ids.filter((item) => item !== id))}>
                <XIcon aria-hidden="true" />
              </Button>
            </li>
          ))}
        </ul>
      ) : null}
      <div className="flex flex-wrap items-end gap-2">
        <Field className="min-w-0 flex-1" label={t('rd.audience.pick_person')}>
          {(control) => (
            <Select {...control} name={`${name}-pick`} value={choice} onChange={(e) => setChoice(e.target.value)}>
              <option value="">{t('rd.answer.chooseEmployee')}</option>
              {free.map((option) => (
                <option key={option.id} value={option.id}>
                  {person(option)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Button
          type="button"
          variant="outline"
          disabled={!choice}
          onClick={() => {
            onChange([...ids, choice]);
            setChoice('');
          }}
        >
          {t('rd.audience.add_person', { list: label })}
        </Button>
      </div>
    </fieldset>
  );
}
