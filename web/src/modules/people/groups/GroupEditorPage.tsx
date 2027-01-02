import { PlusIcon, Trash2Icon, TriangleAlertIcon, UsersIcon } from 'lucide-react';
import { type ReactNode, createContext, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { Link, navigate, useLocationSearch, usePathname } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { jobApi } from '../job/jobApi';
import { isStaleVersion } from '../job/jobForm';
import { ManagerSelect } from '../ManagerSelect';
import { PEOPLE_PATHS } from '../paths';
import { useFieldDefinitions } from '../fields/fieldDefinitions';
import { useBilingual } from '../peopleUi';
import { usePeopleLookups } from '../usePeopleLookups';
import { usePeopleTranslation } from '../usePeopleTranslation';
import {
  CONDITION_FIELDS,
  CONTRACT_TYPES,
  type ConditionValues,
  DESCRIPTION_MAX,
  type GroupErrors,
  type GroupValues,
  ID_FIELDS,
  MAX_CHOICES,
  MAX_CONDITIONS,
  MAX_EXTRA_MANAGERS,
  MAX_IDS,
  MAX_SETS,
  NAME_MAX,
  type Side,
  checkGroup,
  checkMembership,
  conditionPath,
  groupInput,
  groupValues,
  hasErrors,
  looseErrors,
  membershipInput,
  newCondition,
  newRuleSet,
  personPath,
  serverErrors,
  setPath,
} from './groupModel';
import { type Group, type GroupConditionField, type GroupMembers, groupsApi } from './groupsApi';
import { ChipPicker, type ChoiceOption, GroupUsesList, PeoplePicker } from './groupUi';

const PREVIEW_DELAY_MS = 500;
const PREVIEW_SHOWN = 50;
const TEXTAREA =
  'min-h-16 w-full rounded-input border border-input bg-card px-3 py-2 text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring aria-invalid:border-danger-border';

type Lookups = ReturnType<typeof usePeopleLookups> & { places: ReadonlyArray<{ id: string; name_ar: string; name_en: string }> };
/** The company's lists the conditions pick from: read once for the whole form. */
const LookupsContext = createContext<Lookups>({ entities: [], units: [], positions: [], places: [], entity: () => null, unit: () => null, position: () => null });

function GroupLookups({ children }: { children: ReactNode }) {
  const client = useApiClient();
  const lookups = usePeopleLookups();
  const places = useApiLoad(() => jobApi.listWorkLocations(client), [client]);
  const value = useMemo(() => ({ ...lookups, places: places.state.status === 'ready' ? places.state.data.items : [] }), [lookups, places.state]);
  return <LookupsContext.Provider value={value}>{children}</LookupsContext.Provider>;
}

/** Where a saved group is named: a change applies there at once. */
function UsedBy({ id }: { id: string }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { state } = useApiLoad(() => groupsApi.uses(client, id), [client, id]);
  if (state.status !== 'ready' || state.data.items.length === 0) return null;
  return (
    <InlineMessage tone="info">
      <p className="mb-1 font-medium">{t('groups.uses.title')}</p>
      <GroupUsesList uses={state.data.items} />
      <p className="mt-1 text-xs">{t('groups.uses.appliesNow')}</p>
    </InlineMessage>
  );
}

/** `/people/groups/new` and `/people/groups/<id>`: one group, read and (with the right) changed. */
export function GroupRoutePage() {
  const pathname = usePathname();
  const id = decodeURIComponent(pathname.replace(/^\/people\/groups\//, '').replace(/\/+$/, ''));
  return <GroupLookups>{id === 'new' ? <GroupEditor group={null} onReload={() => undefined} /> : <SavedGroup id={id} />}</GroupLookups>;
}

function SavedGroup({ id }: { id: string }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => groupsApi.get(client, id), [client, id]);
  if (state.status === 'loading') return <LoadingState lines={6} label={t('groups.loading')} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} />;
  // A new version (after a reload) starts the form anew.
  return <GroupEditor key={state.data.version} group={state.data} onReload={reload} />;
}

type Preview =
  | { status: 'invalid' }
  | { status: 'loading'; last: GroupMembers | null }
  | { status: 'ready'; data: GroupMembers }
  | { status: 'failed'; failure: ApiFailure };

function GroupEditor({ group, onReload }: { group: Group | null; onReload: () => void }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const mayWrite = usePermissions().can(PERMISSION.employeeWrite);
  const [values, setValues] = useState<GroupValues>(() => groupValues(group));
  const [errors, setErrors] = useState<GroupErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [stale, setStale] = useState(false);
  const readOnly = !mayWrite;
  const name = group ? pick(group.name_ar, group.name_en) : '';
  // People named in the saved group keep their names in the pickers, whoever the search lists.
  const known = useMemo(() => {
    const names = new Map<string, string>();
    for (const person of [...(group?.people.map((named) => named.employee) ?? []), ...(group?.manager ? [group.manager] : []), ...(group?.extra_managers ?? [])]) {
      names.set(person.id, `${pick(person.full_name_ar, person.full_name_en)} (${person.employee_code})`);
    }
    return names;
  }, [group, pick]);

  const update = (patch: Partial<GroupValues>, clear?: string[]) => {
    setValues((prev) => ({ ...prev, ...patch }));
    if (clear) setErrors((prev) => Object.fromEntries(Object.entries(prev).filter(([path]) => !clear.some((prefix) => path.startsWith(prefix)))));
  };
  /** A removal moves the numbers of what follows: the old problems no longer point at the right place. */
  const restructure = (patch: Partial<GroupValues>) => {
    setValues((prev) => ({ ...prev, ...patch }));
    setErrors({});
  };

  // "Add member" on the list opens the group here, ready to choose a person.
  const people = useRef<HTMLFieldSetElement>(null);
  const atPeople = new URLSearchParams(useLocationSearch()).get('part') === 'people';
  useEffect(() => {
    if (!atPeople) return;
    people.current?.scrollIntoView({ block: 'center' });
    people.current?.querySelector<HTMLElement>('input, select')?.focus({ preventScroll: true });
  }, [atPeople]);

  // Nothing to save until something differs from what was read.
  const unchanged = group !== null && JSON.stringify(groupInput(values)) === JSON.stringify(groupInput(groupValues(group)));
  const preview = usePreview(values, (found) => setErrors((prev) => ({ ...prev, ...found })));

  async function save() {
    setFailure(null);
    setStale(false);
    const found = checkGroup(values);
    setErrors(found);
    if (hasErrors(found)) {
      requestAnimationFrame(() => document.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus());
      return;
    }
    setSaving(true);
    const input = groupInput(values);
    const outcome = await callApi(() => (group ? groupsApi.update(client, group.id, input, group.version) : groupsApi.create(client, input)));
    setSaving(false);
    if (outcome.ok) {
      navigate(`${PEOPLE_PATHS.groups}?saved=1`);
      return;
    }
    if (isStaleVersion(outcome.failure.details)) {
      setStale(true);
      return;
    }
    const mapped = serverErrors(outcome.failure.details);
    setErrors(mapped);
    if (!hasErrors(mapped)) setFailure(outcome.failure);
    else requestAnimationFrame(() => document.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus());
  }

  const loose = looseErrors(errors, values);
  const error = (path: string) => (errors[path] ? t(errors[path]) : undefined);

  return (
    <>
      <PageHeader
        title={group ? (readOnly ? name : t('groups.editTitle', { name })) : t('groups.newTitle')}
        subtitle={t('groups.editorSubtitle')}
        actions={
          <Button asChild variant="outline">
            <Link href={PEOPLE_PATHS.groups}>{t('groups.backToList')}</Link>
          </Button>
        }
      />
      <div className="grid grid-cols-1 gap-6 xl:grid-cols-5">
        <form
          noValidate
          className="flex flex-col gap-5 xl:col-span-3"
          onSubmit={(event) => {
            event.preventDefault();
            void save();
          }}
        >
          {stale ? (
            <InlineMessage tone="warning" role="alert">
              {t('groups.stale')}{' '}
              <Button type="button" size="sm" variant="outline" onClick={onReload}>
                {t('groups.reload')}
              </Button>
            </InlineMessage>
          ) : hasErrors(errors) ? (
            <InlineMessage tone="danger" role="alert">
              <p>{t('form.error.summary')}</p>
              {loose.length > 0 ? (
                <ul className="mt-1 list-inside list-disc">
                  {loose.map((key) => (
                    <li key={key}>{t(key)}</li>
                  ))}
                </ul>
              ) : null}
            </InlineMessage>
          ) : failure ? (
            <SaveFailureMessage failure={failure} />
          ) : null}
          {readOnly ? <InlineMessage tone="info">{t('groups.readOnly')}</InlineMessage> : null}
          {group ? <UsedBy id={group.id} /> : null}
          <fieldset disabled={readOnly || saving} className="flex min-w-0 flex-col gap-5">
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
              <Field label={t('groups.field.nameAr')} required error={error('name_ar')}>
                {(control) => <Input {...control} name="name_ar" lang="ar" dir="rtl" maxLength={NAME_MAX} value={values.name_ar} onChange={(e) => update({ name_ar: e.target.value }, ['name_ar'])} />}
              </Field>
              <Field label={t('groups.field.nameEn')} required error={error('name_en')}>
                {(control) => <Input {...control} name="name_en" lang="en" dir="ltr" maxLength={NAME_MAX} value={values.name_en} onChange={(e) => update({ name_en: e.target.value }, ['name_en'])} />}
              </Field>
            </div>
            <Field label={t('groups.field.description')} hint={t('groups.field.descriptionCount', { n: values.description.length, max: DESCRIPTION_MAX })} error={error('description')}>
              {(control) => <textarea {...control} name="description" rows={2} className={TEXTAREA} maxLength={DESCRIPTION_MAX} value={values.description} onChange={(e) => update({ description: e.target.value }, ['description'])} />}
            </Field>
            <fieldset className="flex flex-col gap-3 rounded-card border border-border p-4">
              <legend className="px-1 text-sm font-semibold">{t('groups.managers.title')}</legend>
              <p className="text-xs text-muted-foreground">{t('groups.field.managerHint')}</p>
              <ManagerSelect
                name="manager_employee_id"
                label={t('groups.field.manager')}
                emptyLabel={t('groups.noManagerOption')}
                value={values.manager_employee_id}
                error={error('manager_employee_id')}
                onChange={(id) =>
                  // The one chosen as the main manager is no longer one of the others.
                  update({ manager_employee_id: id, extra_manager_ids: values.extra_manager_ids.filter((other) => other !== id) }, ['manager_employee_id', 'extra_manager_ids'])
                }
              />
              <ExtraManagers
                ids={values.extra_manager_ids}
                main={values.manager_employee_id}
                known={known}
                errors={errors}
                readOnly={readOnly}
                onChange={(extra_manager_ids) => update({ extra_manager_ids }, ['manager_employee_id', 'extra_manager_ids'])}
              />
            </fieldset>

            <fieldset className="flex flex-col gap-2">
              <legend className="mb-1 text-sm font-medium">{t('groups.field.kind')}</legend>
              {(['DYNAMIC', 'STATIC'] as const).map((kind) => (
                <label key={kind} className="flex min-h-(--control-height) items-start gap-2 text-sm">
                  <input type="radio" name="kind" className="mt-1 size-4 accent-primary" checked={values.kind === kind} onChange={() => restructure({ kind })} />
                  <span className="flex flex-col">
                    <span className="font-medium">{t(`groups.kind.${kind}`)}</span>
                    <span className="text-xs text-muted-foreground">{t(`groups.kindHint.${kind}`)}</span>
                  </span>
                </label>
              ))}
            </fieldset>

            {values.kind === 'DYNAMIC' ? (
              <>
                <RuleSets side="include" values={values} errors={errors} onChange={update} onRestructure={restructure} />
                <RuleSets side="exclude" values={values} errors={errors} onChange={update} onRestructure={restructure} />
              </>
            ) : null}

            <fieldset ref={people} className="flex flex-col gap-3 rounded-card border border-border p-4">
              <legend className="px-1 text-sm font-semibold">{t(values.kind === 'STATIC' ? 'groups.people.members' : 'groups.people.added')}</legend>
              <p className="text-xs text-muted-foreground">{t(values.kind === 'STATIC' ? 'groups.people.membersHint' : 'groups.people.addedHint')}</p>
              <PeoplePicker
                label={t('groups.people.add')}
                name="added"
                ids={values.added}
                known={known}
                error={values.added.map((_, i) => error(personPath(values, 'added', i))).find(Boolean)}
                onChange={(added) => restructure({ added, excluded: values.excluded.filter((id) => !added.includes(id)) })}
              />
            </fieldset>
            {values.kind === 'DYNAMIC' ? (
              <fieldset className="flex flex-col gap-3 rounded-card border border-border p-4">
                <legend className="px-1 text-sm font-semibold">{t('groups.people.excludedTitle')}</legend>
                <p className="text-xs text-muted-foreground">{t('groups.people.excludedHint')}</p>
                <PeoplePicker
                  label={t('groups.people.leave')}
                  name="excluded"
                  ids={values.excluded}
                  known={known}
                  error={values.excluded.map((_, i) => error(personPath(values, 'excluded', i))).find(Boolean)}
                  onChange={(excluded) => restructure({ excluded, added: values.added.filter((id) => !excluded.includes(id)) })}
                />
              </fieldset>
            ) : null}
          </fieldset>
          {readOnly ? null : (
            <div className="flex flex-wrap gap-2">
              <Button type="submit" disabled={saving || unchanged}>
                {saving ? t('common.saving') : group ? t('common.save') : t('groups.create')}
              </Button>
              <Button asChild variant="outline">
                <Link href={PEOPLE_PATHS.groups}>{t('common.cancel')}</Link>
              </Button>
            </div>
          )}
        </form>
        <PreviewPanel preview={preview} values={values} />
      </div>
    </>
  );
}

/** The managers beside the main one: a button opens the list; each chosen one is a chip that can be taken away. */
function ExtraManagers({
  ids,
  main,
  known,
  errors,
  readOnly,
  onChange,
}: {
  ids: readonly string[];
  main: string;
  known: ReadonlyMap<string, string>;
  errors: GroupErrors;
  readOnly: boolean;
  onChange: (ids: string[]) => void;
}) {
  const { t } = usePeopleTranslation();
  const [adding, setAdding] = useState(false);
  const wrong = ids.filter((_, i) => errors[`extra_manager_ids[${i}]`]);
  const problem = errors.extra_manager_ids ?? ids.map((_, i) => errors[`extra_manager_ids[${i}]`]).find(Boolean);
  if (ids.length === 0 && readOnly) return null;
  if (ids.length === 0 && !adding) {
    return (
      <div className="flex flex-col items-start gap-1">
        <Button type="button" size="sm" variant="outline" disabled={!main} onClick={() => setAdding(true)}>
          <PlusIcon aria-hidden="true" />
          {t('groups.managers.add')}
        </Button>
        {main ? null : <p className="text-xs text-muted-foreground">{t('groups.managers.mainFirst')}</p>}
      </div>
    );
  }
  return (
    <PeoplePicker
      label={t('groups.managers.add')}
      name="extra_manager_ids"
      ids={ids}
      known={known}
      without={main}
      max={MAX_EXTRA_MANAGERS}
      wrongIds={wrong}
      error={problem ? t(problem) : undefined}
      onChange={onChange}
    />
  );
}

/** Who the form's definition holds today, asked again a moment after each change (only when it is complete). */
function usePreview(values: GroupValues, onRefused: (errors: GroupErrors) => void): Preview {
  const client = useApiClient();
  const local = checkMembership(values);
  const valid = !hasErrors(local);
  const body = JSON.stringify(membershipInput(values));
  const [preview, setPreview] = useState<Preview>({ status: 'loading', last: null });
  useEffect(() => {
    if (!valid) {
      setPreview({ status: 'invalid' });
      return;
    }
    setPreview((prev) => ({ status: 'loading', last: prev.status === 'ready' ? prev.data : prev.status === 'loading' ? prev.last : null }));
    let current = true;
    const timer = window.setTimeout(() => {
      void callApi(() => groupsApi.preview(client, JSON.parse(body))).then((outcome) => {
        if (!current) return;
        if (outcome.ok) {
          setPreview({ status: 'ready', data: outcome.data });
          return;
        }
        const found = serverErrors(outcome.failure.details);
        if (hasErrors(found)) {
          onRefused(found);
          setPreview({ status: 'invalid' });
        } else setPreview({ status: 'failed', failure: outcome.failure });
      });
    }, PREVIEW_DELAY_MS);
    return () => {
      current = false;
      window.clearTimeout(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- the body string is the definition; onRefused is a setter
  }, [client, body, valid]);
  return preview;
}

function PreviewPanel({ preview, values }: { preview: Preview; values: GroupValues }) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const [all, setAll] = useState(false);
  const data = preview.status === 'ready' ? preview.data : preview.status === 'loading' ? preview.last : null;
  const shown = data ? (all ? data.items : data.items.slice(0, PREVIEW_SHOWN)) : [];
  const reason = (member: GroupMembers['items'][number]) =>
    member.reason === 'NAMED' ? t('groups.reason.named') : t('groups.reason.set', { n: (member.rule_set ?? 0) + 1 });
  return (
    <section aria-labelledby="group-preview-title" className="flex flex-col gap-3 self-start rounded-card border border-border bg-muted p-4 xl:col-span-2">
      <h2 id="group-preview-title" className="flex items-center gap-2 text-base font-semibold">
        <UsersIcon className="size-4" aria-hidden="true" />
        {t('groups.preview.title')}
      </h2>
      <div role="status" aria-live="polite" className="flex flex-col gap-2 text-sm">
        {preview.status === 'invalid' ? <p className="text-muted-foreground">{t('groups.preview.invalid')}</p> : null}
        {preview.status === 'loading' ? <p className="text-muted-foreground">{t(preview.last ? 'groups.preview.updating' : 'groups.preview.loading')}</p> : null}
        {data ? <p className="font-medium">{t('groups.preview.total', { n: data.total })}</p> : null}
      </div>
      {preview.status === 'failed' ? <ApiFailureState failure={preview.failure} headingLevel={3} /> : null}
      {data?.limited ? <InlineMessage tone="info">{t('groups.preview.limited')}</InlineMessage> : null}
      {data && data.total === 0 ? (
        <InlineMessage tone="warning">
          <span className="inline-flex items-start gap-2">
            <TriangleAlertIcon className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
            {t(values.kind === 'DYNAMIC' && values.include.length === 0 && values.added.length === 0 ? 'groups.preview.noRules' : 'groups.preview.empty')}
          </span>
        </InlineMessage>
      ) : null}
      {shown.length > 0 ? (
        <ul aria-label={t('groups.preview.listLabel')} className="flex flex-col divide-y divide-border rounded-input border border-border bg-card">
          {shown.map((member) => (
            <li key={member.employee.id} className="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-sm">
              <span>
                {pick(member.employee.full_name_ar, member.employee.full_name_en)}{' '}
                <span className="text-xs text-muted-foreground">
                  (<bdi>{member.employee.employee_code}</bdi>)
                </span>
              </span>
              <span className="text-xs text-muted-foreground">{reason(member)}</span>
            </li>
          ))}
        </ul>
      ) : null}
      {data && data.items.length > PREVIEW_SHOWN ? (
        <Button type="button" size="sm" variant="ghost" className="self-start" aria-expanded={all} onClick={() => setAll((value) => !value)}>
          {all ? t('groups.preview.showFewer') : t('groups.preview.showAll', { n: data.items.length })}
        </Button>
      ) : null}
      {data && data.items.length < data.total ? <p className="text-xs text-muted-foreground">{t('groups.preview.firstOnly', { n: data.items.length })}</p> : null}
    </section>
  );
}

/** The include (or exclude) rule sets: any set may hold; inside a set every condition must hold. */
function RuleSets({
  side,
  values,
  errors,
  onChange,
  onRestructure,
}: {
  side: Side;
  values: GroupValues;
  errors: GroupErrors;
  onChange: (patch: Partial<GroupValues>, clear?: string[]) => void;
  onRestructure: (patch: Partial<GroupValues>) => void;
}) {
  const { t } = usePeopleTranslation();
  const sets = values[side];
  const setCondition = (s: number, c: number, condition: ConditionValues) =>
    onChange(
      { [side]: sets.map((set, i) => (i === s ? { conditions: set.conditions.map((old, j) => (j === c ? condition : old)) } : set)) },
      [`${conditionPath(side, s, c)}.`, setPath(side, s)],
    );
  return (
    <fieldset className="flex flex-col gap-3 rounded-card border border-border p-4">
      <legend className="px-1 text-sm font-semibold">{t(`groups.sets.${side}.title`)}</legend>
      <p className="text-xs text-muted-foreground">{t(`groups.sets.${side}.hint`)}</p>
      {sets.length === 0 ? <p className="text-sm text-muted-foreground">{t(`groups.sets.${side}.none`)}</p> : null}
      {sets.map((set, s) => (
        <div key={s} className="flex flex-col gap-3">
          {s > 0 ? (
            <p className="self-center rounded-badge border border-border bg-card px-3 py-0.5 text-xs font-semibold">{t('groups.sets.or')}</p>
          ) : null}
          <fieldset className="flex flex-col gap-3 rounded-input border border-border bg-card p-3">
            <legend className="px-1 text-sm font-medium">{t(`groups.sets.${side}.set`, { n: s + 1 })}</legend>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <p className="text-xs text-muted-foreground">{t('groups.sets.allMustHold')}</p>
              <Button type="button" size="sm" variant="ghost" onClick={() => onRestructure({ [side]: sets.filter((_, i) => i !== s) })}>
                <Trash2Icon aria-hidden="true" />
                {t(`groups.sets.${side}.remove`, { n: s + 1 })}
              </Button>
            </div>
            {errors[setPath(side, s)] ? (
              <p className="text-xs font-medium text-danger-fg" role="alert">
                {t(errors[setPath(side, s)]!)}
              </p>
            ) : null}
            {set.conditions.map((condition, c) => (
              <div key={c} className="flex flex-col gap-2">
                {c > 0 ? <p className="text-xs font-semibold text-muted-foreground">{t('groups.sets.and')}</p> : null}
                <ConditionEditor
                  path={conditionPath(side, s, c)}
                  n={c + 1}
                  condition={condition}
                  errors={errors}
                  onChange={(next) => setCondition(s, c, next)}
                  onRemove={() => onRestructure({ [side]: sets.map((old, i) => (i === s ? { conditions: old.conditions.filter((_, j) => j !== c) } : old)) })}
                />
              </div>
            ))}
            {set.conditions.length < MAX_CONDITIONS ? (
              <Button
                type="button"
                size="sm"
                variant="outline"
                className="self-start"
                onClick={() => onChange({ [side]: sets.map((old, i) => (i === s ? { conditions: [...old.conditions, newCondition()] } : old)) }, [setPath(side, s)])}
              >
                <PlusIcon aria-hidden="true" />
                {t('groups.sets.addCondition', { n: s + 1 })}
              </Button>
            ) : null}
          </fieldset>
        </div>
      ))}
      {sets.length < MAX_SETS ? (
        <Button type="button" variant="outline" size="sm" className="self-start" onClick={() => onChange({ [side]: [...sets, newRuleSet()] })}>
          <PlusIcon aria-hidden="true" />
          {t(`groups.sets.${side}.add`)}
        </Button>
      ) : null}
    </fieldset>
  );
}

/** One condition: what it looks at, then the value it takes. */
function ConditionEditor({
  path,
  n,
  condition,
  errors,
  onChange,
  onRemove,
}: {
  path: string;
  n: number;
  condition: ConditionValues;
  errors: GroupErrors;
  onChange: (condition: ConditionValues) => void;
  onRemove: () => void;
}) {
  const { t } = usePeopleTranslation();
  const error = (member: string) => (errors[`${path}.${member}`] ? t(errors[`${path}.${member}`]!) : undefined);
  const name = path.replace(/[[\].]/g, '-');
  return (
    <div className="flex flex-col gap-3 rounded-input border border-border p-3">
      <div className="flex flex-wrap items-end gap-2">
        <Field className="min-w-0 flex-1" label={t('groups.condition.field', { n })}>
          {(control) => (
            <Select {...control} name={`${name}-field`} value={condition.field} onChange={(e) => onChange(newCondition(e.target.value as GroupConditionField))}>
              {CONDITION_FIELDS.map((field) => (
                <option key={field} value={field}>
                  {t(`groups.condition.fields.${field}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Button type="button" variant="ghost" size="icon" aria-label={t('groups.condition.remove', { n })} onClick={onRemove}>
          <Trash2Icon aria-hidden="true" />
        </Button>
      </div>
      {ID_FIELDS.has(condition.field) ? (
        <IdsInput name={name} condition={condition} error={error('ids')} onChange={(ids) => onChange({ ...condition, ids })} />
      ) : condition.field === 'CONTRACT_TYPE' ? (
        <fieldset aria-describedby={error('values') ? `${name}-values-error` : undefined} className="flex flex-col gap-1">
          <legend className="text-sm font-medium">{t('groups.condition.contractLegend')}</legend>
          {CONTRACT_TYPES.map((type) => (
            <label key={type} className="flex min-h-(--control-height) items-center gap-2 text-sm">
              <input
                type="checkbox"
                className="size-4 accent-primary"
                aria-invalid={error('values') ? true : undefined}
                checked={condition.values.includes(type)}
                onChange={(e) => onChange({ ...condition, values: e.target.checked ? [...condition.values, type] : condition.values.filter((value) => value !== type) })}
              />
              {t(`groups.condition.contract.${type}`)}
            </label>
          ))}
          {error('values') ? (
            <p id={`${name}-values-error`} className="text-xs font-medium text-danger-fg">
              {error('values')}
            </p>
          ) : null}
        </fieldset>
      ) : condition.field === 'CUSTOM_FIELD' ? (
        <CompanyFieldInput name={name} condition={condition} error={error} onChange={onChange} />
      ) : condition.field === 'SERVICE_MONTHS' ? (
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field label={t('groups.condition.minMonths')} hint={t('groups.condition.monthsHint')} error={error('min')}>
            {(control) => <Input {...control} name={`${name}-min`} inputMode="numeric" dir="ltr" value={condition.min} onChange={(e) => onChange({ ...condition, min: e.target.value })} />}
          </Field>
          <Field label={t('groups.condition.maxMonths')} hint={t('groups.condition.monthsHint')} error={error('max')}>
            {(control) => <Input {...control} name={`${name}-max`} inputMode="numeric" dir="ltr" value={condition.max} onChange={(e) => onChange({ ...condition, max: e.target.value })} />}
          </Field>
        </div>
      ) : (
        <Field label={t('groups.condition.probationLabel')} error={error('in_probation')}>
          {(control) => (
            <Select {...control} name={`${name}-probation`} value={condition.in_probation} onChange={(e) => onChange({ ...condition, in_probation: e.target.value as 'true' | 'false' })}>
              <option value="true">{t('groups.condition.probation.true')}</option>
              <option value="false">{t('groups.condition.probation.false')}</option>
            </Select>
          )}
        </Field>
      )}
    </div>
  );
}

/** The ids of a condition, picked by name from the company's own lists. */
function IdsInput({ name, condition, error, onChange }: { name: string; condition: ConditionValues; error?: string; onChange: (ids: string[]) => void }) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const lookups = useContext(LookupsContext);
  const label = t(`groups.condition.pick.${condition.field}`);
  if (condition.field === 'MANAGER' || condition.field === 'UNDER_EMPLOYEE') {
    return <PeoplePicker label={label} name={`${name}-ids`} ids={condition.ids} known={new Map()} error={error} max={MAX_IDS} onChange={onChange} />;
  }
  const options: ChoiceOption[] =
    condition.field === 'LEGAL_ENTITY'
      ? lookups.entities.map((entity) => ({ id: entity.id, label: pick(entity.name_ar, entity.name_en) }))
      : condition.field === 'ORG_UNIT'
        ? lookups.units.map((unit) => ({ id: unit.id, label: pick(unit.name_ar, unit.name_en) }))
        : condition.field === 'POSITION'
          ? lookups.positions.map((position) => ({ id: position.id, label: pick(position.title_ar, position.title_en) }))
          : lookups.places.map((place) => ({ id: place.id, label: pick(place.name_ar, place.name_en) }));
  return (
    <ChipPicker
      label={label}
      name={`${name}-ids`}
      ids={condition.ids}
      options={options}
      error={error}
      hint={condition.field === 'ORG_UNIT' ? t('groups.condition.unitHint') : undefined}
      max={MAX_IDS}
      unknownLabel={t('groups.unknownItem')}
      onChange={onChange}
    />
  );
}

/**
 * A choice field of the company and the choices that count. A stored field this reader cannot see (archived, or
 * personal) keeps its place: it is never swapped for another one without a word.
 */
function CompanyFieldInput({
  name,
  condition,
  error,
  onChange,
}: {
  name: string;
  condition: ConditionValues;
  error: (member: string) => string | undefined;
  onChange: (condition: ConditionValues) => void;
}) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const { state, reload } = useFieldDefinitions();
  if (state.status === 'loading') return <LoadingState lines={2} label={t('groups.condition.fieldsLoading')} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />;
  const fields = state.data.items.filter((field) => field.field_type === 'SINGLE_CHOICE' || field.field_type === 'MULTI_CHOICE');
  const chosen = fields.find((field) => field.id === condition.field_id);
  return (
    <div className="flex flex-col gap-3">
      <Field label={t('groups.condition.companyField')} hint={fields.length === 0 ? t('groups.condition.noChoiceFields') : undefined} error={error('field_id')}>
        {(control) => (
          <Select {...control} name={`${name}-field_id`} value={condition.field_id} onChange={(e) => onChange({ ...condition, field_id: e.target.value, values: [] })}>
            <option value="">{t('groups.choose')}</option>
            {condition.field_id && !chosen ? <option value={condition.field_id}>{t('groups.condition.unknownField')}</option> : null}
            {fields.map((field) => (
              <option key={field.id} value={field.id}>
                {pick(field.label_ar, field.label_en)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {condition.field_id ? (
        <ChipPicker
          label={t('groups.condition.pick.CUSTOM_FIELD')}
          name={`${name}-values`}
          ids={condition.values}
          options={(chosen?.options ?? []).map((option) => ({ id: option.id, label: pick(option.label_ar, option.label_en) }))}
          error={error('values')}
          max={MAX_CHOICES}
          unknownLabel={t('groups.unknownItem')}
          onChange={(values) => onChange({ ...condition, values })}
        />
      ) : null}
    </div>
  );
}
