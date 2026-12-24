import { UsersIcon, XIcon } from 'lucide-react';
import { Link } from '@/app/router';
import { useEffect, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { toLatinDigits } from '@/lib/digits';
import { useVisibleEmployees } from '@/modules/people/employeeDirectory';
import { groupsApi } from '@/modules/people/groups/groupsApi';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { shortRef } from '../approvalsForms';
import { approvalsApi } from '../approvalsApi';
import type { Audience, AudiencePreview } from '../approvalsTypes';
import { usePersonLabel, usePick } from '../approvalsUi';
import { useDirectory } from '../pickers';
import { useApprovalsTranslation } from '../useApprovalsTranslation';
import { isAllEmployees } from './designerUi';
import type { DesignerContext } from './RequestTypeDesigner';

/** The most groups one audience may name (contract `Audience.group_ids`). */
const MAX_AUDIENCE_GROUPS = 20;

interface Values {
  mode: 'all' | 'rules';
  legal_entity_ids: string[];
  org_unit_ids: string[];
  min_service_months: string;
  role_codes: string[];
  /** Employee groups (T-0172): a member of any of them passes this rule. */
  group_ids: string[];
  include: string[];
  exclude: string[];
}

function valuesOf(audience: Audience | null | undefined): Values {
  return {
    mode: isAllEmployees(audience) ? 'all' : 'rules',
    legal_entity_ids: [...(audience?.legal_entity_ids ?? [])],
    org_unit_ids: [...(audience?.org_unit_ids ?? [])],
    min_service_months: audience?.min_service_months ? String(audience.min_service_months) : '',
    role_codes: [...(audience?.role_codes ?? [])],
    group_ids: [...(audience?.group_ids ?? [])],
    include: [...(audience?.include ?? [])],
    exclude: [...(audience?.exclude ?? [])],
  };
}

/** Values → API audience (empty = every active employee); null when the months value is not 1–600. */
export function toAudience(values: Values): Audience | null {
  if (values.mode === 'all') return {};
  const text = toLatinDigits(values.min_service_months.trim());
  let months: number | null = null;
  if (text) {
    if (!/^\d{1,3}$/.test(text) || Number(text) < 1 || Number(text) > 600) return null;
    months = Number(text);
  }
  return {
    legal_entity_ids: values.legal_entity_ids,
    org_unit_ids: values.org_unit_ids,
    min_service_months: months,
    role_codes: values.role_codes,
    // Not sent when empty (contract): an audience without groups stays exactly as before.
    ...(values.group_ids.length > 0 ? { group_ids: values.group_ids } : {}),
    include: values.include,
    exclude: values.exclude,
  };
}

/** Tab «من يقدّم» (spec 10 §3.3): everyone, or AND rules + always-allowed and never-allowed people; live count. */
export function AudienceTab({ context }: { context: DesignerContext }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const person = usePersonLabel();
  const { type, setDirty, reloadType, notify } = context;
  const entities = useApiLoad(() => approvalsApi.listLegalEntities(client), [client]);
  const units = useApiLoad(() => approvalsApi.listOrgUnits(client), [client]);
  const { roles } = useDirectory();
  const employees = useVisibleEmployees({ activeOnly: true });
  const [values, setValues] = useState<Values>(() => valuesOf(type.audience));
  const [saved, setSaved] = useState<Values>(() => valuesOf(type.audience));
  const [monthsError, setMonthsError] = useState<string | undefined>();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [preview, setPreview] = useState<{ status: 'idle' | 'loading' } | { status: 'ready'; data: AudiencePreview } | { status: 'failed'; failure: ApiFailure }>({ status: 'idle' });
  const [showSample, setShowSample] = useState(false);
  const isDirty = JSON.stringify(values) !== JSON.stringify(saved);
  const people = employees.state.status === 'ready' ? employees.state.data.items : [];
  const nameOf = (id: string) => {
    const found = people.find((employee) => employee.id === id);
    return found ? person(found) : shortRef(id);
  };

  useEffect(() => setDirty('audience', isDirty), [isDirty, setDirty]);

  async function count(audience: Audience) {
    setPreview({ status: 'loading' });
    const outcome = await callApi(() => approvalsApi.previewAudience(client, type.id, audience));
    setPreview(outcome.ok ? { status: 'ready', data: outcome.data } : { status: 'failed', failure: outcome.failure });
  }

  // The count of the saved audience when the tab opens.
  useEffect(() => {
    void count(toAudience(saved) ?? {});
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once per tab open
  }, []);

  const set = <K extends keyof Values>(key: K, value: Values[K]) => {
    setValues((prev) => ({ ...prev, [key]: value }));
    if (key === 'min_service_months') setMonthsError(undefined);
  };
  const toggle = (key: 'legal_entity_ids' | 'org_unit_ids' | 'role_codes', id: string, on: boolean) =>
    set(key, on ? [...values[key], id] : values[key].filter((value) => value !== id));

  function current(): Audience | null {
    const audience = toAudience(values);
    if (!audience) setMonthsError(t('rd.audience.months_invalid'));
    return audience;
  }

  async function save() {
    setFailure(null);
    const audience = current();
    if (!audience) return;
    setSaving(true);
    const outcome = await callApi(() => approvalsApi.saveAudience(client, type.id, audience));
    setSaving(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    const next = valuesOf(outcome.data.audience);
    setValues(next);
    setSaved(next);
    notify(t('rd.audience.saved'));
    reloadType();
    void count(audience);
  }

  const checkbox = (key: 'legal_entity_ids' | 'org_unit_ids' | 'role_codes', id: string, label: string) => (
    <label key={id} className="flex min-h-(--control-height) items-center gap-2 text-sm">
      <input type="checkbox" className="size-4 accent-primary" checked={values[key].includes(id)} onChange={(e) => toggle(key, id, e.target.checked)} />
      {label}
    </label>
  );

  return (
    <div className="flex max-w-3xl flex-col gap-5">
      <fieldset className="flex flex-col gap-1">
        <legend className="mb-1 text-sm font-medium">{t('rd.audience.label')}</legend>
        {(['all', 'rules'] as const).map((mode) => (
          <label key={mode} className="flex min-h-(--control-height) items-center gap-2 text-sm">
            <input type="radio" name="audience_mode" className="size-4 accent-primary" checked={values.mode === mode} onChange={() => set('mode', mode)} />
            {mode === 'all' ? t('rd.audience.all') : t('rd.audience.rules')}
          </label>
        ))}
      </fieldset>

      {values.mode === 'rules' ? (
        <>
          <p className="text-sm text-muted-foreground">{t('rd.audience.and_note')}</p>
          <fieldset className="flex flex-col gap-1 rounded-card border border-border p-4">
            <legend className="px-1 text-sm font-semibold">{t('rd.audience.entity')}</legend>
            {entities.state.status === 'loading' ? <p className="text-sm text-muted-foreground">{t('common.loadingMore')}</p> : null}
            {entities.state.status === 'failed' ? <p className="text-sm text-muted-foreground">{t('rd.audience.list_failed')}</p> : null}
            {entities.state.status === 'ready' ? entities.state.data.items.map((entity) => checkbox('legal_entity_ids', entity.id, pick(entity.name_ar, entity.name_en))) : null}
          </fieldset>
          <fieldset className="flex flex-col gap-1 rounded-card border border-border p-4">
            <legend className="px-1 text-sm font-semibold">{t('rd.audience.unit')}</legend>
            {units.state.status === 'loading' ? <p className="text-sm text-muted-foreground">{t('common.loadingMore')}</p> : null}
            {units.state.status === 'failed' ? <p className="text-sm text-muted-foreground">{t('rd.audience.list_failed')}</p> : null}
            {units.state.status === 'ready' ? units.state.data.items.map((unit) => checkbox('org_unit_ids', unit.id, pick(unit.name_ar, unit.name_en))) : null}
          </fieldset>
          <Field className="max-w-60" label={t('rd.audience.tenure_label')} hint={t('rd.audience.tenure_hint')} error={monthsError}>
            {(control) => <Input {...control} name="min_service_months" inputMode="numeric" dir="ltr" value={values.min_service_months} onChange={(e) => set('min_service_months', e.target.value)} />}
          </Field>
          <fieldset className="flex flex-col gap-1 rounded-card border border-border p-4">
            <legend className="px-1 text-sm font-semibold">{t('rd.audience.role')}</legend>
            {roles === undefined ? <p className="text-sm text-muted-foreground">{t('common.loadingMore')}</p> : null}
            {roles === null ? <p className="text-sm text-muted-foreground">{t('rd.audience.list_failed')}</p> : null}
            {(roles ?? []).map((role) => checkbox('role_codes', role.code, pick(role.name_ar, role.name_en)))}
          </fieldset>
          <GroupsField ids={values.group_ids} failure={failure} onChange={(ids) => set('group_ids', ids)} />
          <PeopleList
            label={t('rd.audience.include')}
            hint={t('rd.audience.include_hint')}
            name="include"
            ids={values.include}
            options={people.filter((employee) => !values.exclude.includes(employee.id))}
            nameOf={nameOf}
            onChange={(ids) => set('include', ids)}
          />
          <PeopleList
            label={t('rd.audience.exclude')}
            hint={t('rd.audience.exclude_hint')}
            name="exclude"
            ids={values.exclude}
            options={people.filter((employee) => !values.include.includes(employee.id))}
            nameOf={nameOf}
            onChange={(ids) => set('exclude', ids)}
          />
        </>
      ) : null}

      <section aria-labelledby="rd-audience-count" className="flex flex-col gap-2 rounded-card border border-border bg-muted p-4">
        <h2 id="rd-audience-count" className="sr-only">
          {t('rd.audience.count_title')}
        </h2>
        <div role="status" aria-live="polite" className="flex flex-wrap items-center gap-2 text-sm">
          <UsersIcon className="size-4" aria-hidden="true" />
          {preview.status === 'loading' || preview.status === 'idle' ? t('rd.audience.counting') : null}
          {preview.status === 'failed' ? t('rd.audience.count_failed') : null}
          {preview.status === 'ready' ? t('rd.audience.count', { count: preview.data.count }) : null}
        </div>
        <div className="flex flex-wrap gap-2">
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={() => {
              const audience = current();
              if (audience) void count(audience);
            }}
          >
            {t('rd.audience.recount')}
          </Button>
          {preview.status === 'ready' && preview.data.sample.length > 0 ? (
            <Button type="button" size="sm" variant="ghost" aria-expanded={showSample} onClick={() => setShowSample((v) => !v)}>
              {t('rd.audience.show_list')}
            </Button>
          ) : null}
        </div>
        {showSample && preview.status === 'ready' ? (
          <ul className="list-inside list-disc text-sm">
            {preview.data.sample.map((id) => (
              <li key={id}>{nameOf(id)}</li>
            ))}
          </ul>
        ) : null}
        {preview.status === 'ready' && preview.data.count === 0 ? <InlineMessage tone="warning">{t('rd.publish.err.audience')}</InlineMessage> : null}
      </section>

      {failure ? <SaveFailureMessage failure={failure} /> : null}
      <div className="flex flex-wrap gap-2">
        <Button type="button" disabled={saving || !isDirty} onClick={() => void save()}>
          {saving ? t('common.saving') : t('common.save')}
        </Button>
        {isDirty ? (
          <Button type="button" variant="outline" disabled={saving} onClick={() => setValues(saved)}>
            {t('rd.undo_edits')}
          </Button>
        ) : null}
      </div>
      <p className="text-xs text-muted-foreground">{t('rd.audience.applies_now')}</p>
    </div>
  );
}

/** A list of chosen employees with «إضافة» from a picker and a remove button per person. */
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
    <fieldset className="flex flex-col gap-2 rounded-card border border-border p-4">
      <legend className="px-1 text-sm font-semibold">{label}</legend>
      <p className="text-xs text-muted-foreground">{hint}</p>
      {ids.length > 0 ? (
        <ul className="flex flex-wrap gap-2">
          {ids.map((id) => (
            <li key={id} className="inline-flex items-center gap-1 rounded-badge border border-border bg-card ps-2 text-sm">
              {nameOf(id)}
              <Button type="button" size="icon" variant="ghost" aria-label={t('rd.audience.remove_person', { name: nameOf(id) })} onClick={() => onChange(ids.filter((value) => value !== id))}>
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

/** «ضمن إحدى المجموعات» (T-0172): up to 20 employee groups; a member of any of them passes this rule. */
function GroupsField({ ids, failure, onChange }: { ids: string[]; failure: ApiFailure | null; onChange: (ids: string[]) => void }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const groups = useApiLoad(() => groupsApi.list(client), [client]);
  const items = groups.state.status === 'ready' ? groups.state.data.items : [];
  const nameOf = (id: string) => {
    const group = items.find((candidate) => candidate.id === id);
    return group ? pick(group.name_ar, group.name_en) : t('rd.audience.group_gone');
  };
  // The server names each group that no longer exists (group_ids[i] NOT_FOUND), or too many.
  const refused = (failure?.details ?? []).filter((detail) => detail.field.startsWith('group_ids'));
  const missing = refused.flatMap((detail) => {
    const index = /^group_ids\[(\d+)\]$/.exec(detail.field)?.[1];
    return detail.code === 'NOT_FOUND' && index !== undefined && ids[Number(index)] ? [nameOf(ids[Number(index)]!)] : [];
  });
  const errorText =
    missing.length > 0
      ? t('rd.audience.group_not_found', { names: missing.join(pick('، ', ', ')) })
      : refused.some((detail) => detail.code === 'TOO_MANY')
        ? t('rd.audience.group_limit', { n: MAX_AUDIENCE_GROUPS })
        : refused.length > 0
          ? t('rd.audience.group_invalid')
          : null;
  const full = ids.length >= MAX_AUDIENCE_GROUPS;
  // A chosen group the list no longer holds stays visible, so it can be taken out.
  const gone = groups.state.status === 'ready' ? ids.filter((id) => !items.some((group) => group.id === id)) : [];
  const toggle = (id: string, on: boolean) => onChange(on ? [...ids, id] : ids.filter((value) => value !== id));
  return (
    <fieldset aria-describedby={errorText ? 'rd-audience-groups-error' : undefined} className="flex flex-col gap-1 rounded-card border border-border p-4">
      <legend className="px-1 text-sm font-semibold">{t('rd.audience.group')}</legend>
      <p className="text-xs text-muted-foreground">{t('rd.audience.group_hint', { n: MAX_AUDIENCE_GROUPS })}</p>
      {groups.state.status === 'loading' ? <p className="text-sm text-muted-foreground">{t('common.loadingMore')}</p> : null}
      {groups.state.status === 'failed' ? <p className="text-sm text-muted-foreground">{t('rd.audience.list_failed')}</p> : null}
      {groups.state.status === 'ready' && items.length === 0 ? <p className="text-sm text-muted-foreground">{t('rd.audience.group_none')}</p> : null}
      {items.map((group) => {
        const on = ids.includes(group.id);
        return (
          <label key={group.id} className="flex min-h-(--control-height) flex-wrap items-center gap-x-2 text-sm">
            <input type="checkbox" className="size-4 accent-primary" checked={on} disabled={!on && full} onChange={(e) => toggle(group.id, e.target.checked)} />
            {pick(group.name_ar, group.name_en)}
            {group.member_count === null ? null : (
              <span className="text-xs text-muted-foreground">
                {group.member_count === 0 ? t('rd.audience.group_empty') : t('rd.audience.group_members', { n: group.member_count })}
              </span>
            )}
          </label>
        );
      })}
      {gone.map((id) => (
        <label key={id} className="flex min-h-(--control-height) items-center gap-2 text-sm">
          <input type="checkbox" className="size-4 accent-primary" checked onChange={() => toggle(id, false)} />
          {t('rd.audience.group_gone')}
        </label>
      ))}
      {full ? <p className="text-xs text-muted-foreground">{t('rd.audience.group_full', { n: MAX_AUDIENCE_GROUPS })}</p> : null}
      {errorText ? (
        <p id="rd-audience-groups-error" role="alert" className="text-xs font-medium text-danger-fg">
          {errorText}
        </p>
      ) : null}
      <Link href={PEOPLE_PATHS.groups} className="self-start text-sm underline underline-offset-4">
        {t('rd.audience.group_manage')}
      </Link>
    </fieldset>
  );
}
