import { XIcon } from 'lucide-react';
import { useId, useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { Choices, type Named } from '../admin/RuleDialog';
import type { RuleErrors } from '../admin/ruleModel';
import { useTasksTranslation } from '../useTasksTranslation';
import { AUDIENCE_MAX, type AudienceDraft, type AudienceMode } from './planModel';
import type { PlanLookups } from './usePlanLookups';

const MODES: readonly AudienceMode[] = ['all', 'named', 'rules'];

/** Employees chosen by name: the chosen ones as removable chips, a list to add from. */
function PeoplePick({
  label,
  hint,
  name,
  ids,
  taken,
  people,
  truncated,
  error,
  onChange,
}: {
  label: string;
  hint: string;
  name: string;
  ids: readonly string[];
  /** Already in the other list: a person is not added and left out at once. */
  taken: readonly string[];
  people: Named[] | null | undefined;
  truncated: boolean;
  error?: string;
  onChange: (ids: string[]) => void;
}) {
  const { t } = useTasksTranslation();
  const [choice, setChoice] = useState('');
  const hintId = useId();
  const nameOf = (id: string) => people?.find((person) => person.id === id)?.name ?? t('plan.form.person_unnamed');
  const free = (people ?? []).filter((person) => !ids.includes(person.id) && !taken.includes(person.id));
  const full = ids.length >= AUDIENCE_MAX.people;
  return (
    <fieldset aria-describedby={hintId} className="flex min-w-0 flex-col gap-2">
      <legend className="mb-1 text-sm font-medium">{label}</legend>
      <p id={hintId} className="text-xs text-muted-foreground">
        {hint}
      </p>
      {ids.length > 0 ? (
        <ul className="flex flex-wrap gap-2">
          {ids.map((id) => (
            <li key={id} className="inline-flex min-w-0 items-center gap-1 rounded-badge border border-border bg-card ps-2 text-sm">
              <span className="min-w-0 break-words">{nameOf(id)}</span>
              <Button type="button" size="icon" variant="ghost" aria-label={t('plan.form.remove_person', { name: nameOf(id), list: label })} onClick={() => onChange(ids.filter((other) => other !== id))}>
                <XIcon aria-hidden="true" />
              </Button>
            </li>
          ))}
        </ul>
      ) : null}
      {people === null ? <p className="text-sm text-muted-foreground">{t('plan.form.people_failed')}</p> : null}
      <div className="flex flex-wrap items-end gap-2">
        <Field className="min-w-0 flex-1" label={t('plan.form.person')} error={error}>
          {(control) => (
            <Select {...control} name={`${name}-pick`} value={choice} disabled={people === undefined || full} onChange={(event) => setChoice(event.target.value)}>
              <option value="">{t(people === undefined ? 'rule.names_loading' : 'plan.form.pick_person')}</option>
              {free.map((person) => (
                <option key={person.id} value={person.id}>
                  {person.name}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Button
          type="button"
          variant="outline"
          disabled={!choice}
          aria-label={t('plan.form.add_person', { list: label })}
          onClick={() => {
            onChange([...ids, choice]);
            setChoice('');
          }}
        >
          {t('plan.form.add')}
        </Button>
      </div>
      {truncated ? <p className="text-xs text-muted-foreground">{t('plan.form.people_truncated')}</p> : null}
      {full ? <p className="text-xs text-muted-foreground">{t('plan.form.people_full', { n: AUDIENCE_MAX.people })}</p> : null}
    </fieldset>
  );
}

/**
 * Who an exit plan applies to: everyone, only people named, or whoever meets every condition. Each choice
 * says what it does and which plan wins when two fit (the server's `tasks::exit_plans::choose`).
 */
export function PlanAudience({
  value,
  onChange,
  lookups,
  errors,
}: {
  value: AudienceDraft;
  onChange: (next: AudienceDraft) => void;
  lookups: PlanLookups;
  errors: RuleErrors;
}) {
  const { t } = useTasksTranslation();
  const id = useId();
  const set = (patch: Partial<AudienceDraft>) => onChange({ ...value, ...patch });
  /** The first problem named under `audience.<field>` (the server names a gone role or group by its place). */
  const problem = (field: string, params: Record<string, unknown> = {}) => {
    const key = `audience.${field}`;
    const code = errors[key] ?? Object.entries(errors).find(([name]) => name.startsWith(`${key}[`))?.[1];
    return code ? t(`plan.aud_err.${code}`, { ...params, defaultValue: t('rule.err.INVALID_VALUE') }) : undefined;
  };
  return (
    <div className="flex min-w-0 flex-col gap-4">
      <div role="radiogroup" aria-label={t('plan.form.who')} className="flex flex-col gap-2">
        {MODES.map((mode) => (
          <label key={mode} className="flex cursor-pointer items-start gap-3 rounded-card border border-border p-3 has-checked:border-primary">
            <input
              type="radio"
              name={`audience-mode-${id}`}
              className="mt-1 size-4 shrink-0 accent-primary"
              checked={value.mode === mode}
              aria-labelledby={`${id}-${mode}-title`}
              aria-describedby={`${id}-${mode}-effect`}
              onChange={() => set({ mode })}
            />
            <span className="flex min-w-0 flex-col gap-1">
              <span id={`${id}-${mode}-title`} className="text-sm font-medium">
                {t(`plan.mode.${mode}.title`)}
              </span>
              <span id={`${id}-${mode}-effect`} className="text-xs text-muted-foreground">
                {t(`plan.mode.${mode}.effect`)}
              </span>
            </span>
          </label>
        ))}
      </div>
      {errors.audience ? (
        <p role="alert" className="text-xs font-medium text-danger-fg">
          {t('plan.aud_err.rules_empty')}
        </p>
      ) : null}

      {value.mode === 'rules' ? (
        <>
          <p className="text-sm text-muted-foreground">{t('plan.form.and_note')}</p>
          <Choices
            label={t('plan.form.entities')}
            items={lookups.entities}
            chosen={value.entityIds}
            max={AUDIENCE_MAX.entities}
            onChange={(entityIds) => set({ entityIds })}
            error={problem('legal_entity_ids', { max: AUDIENCE_MAX.entities })}
          />
          <Choices
            label={t('plan.form.units')}
            hint={t('plan.form.units_hint')}
            items={lookups.units}
            chosen={value.unitIds}
            max={AUDIENCE_MAX.units}
            onChange={(unitIds) => set({ unitIds })}
            error={problem('org_unit_ids', { max: AUDIENCE_MAX.units })}
          />
          <Choices
            label={t('plan.form.roles')}
            hint={t('plan.form.roles_hint')}
            items={lookups.roles}
            chosen={value.roleCodes}
            max={AUDIENCE_MAX.roles}
            onChange={(roleCodes) => set({ roleCodes })}
            error={problem('role_codes', { max: AUDIENCE_MAX.roles })}
          />
          <div className="flex flex-col gap-1">
            <Choices
              label={t('plan.form.groups')}
              hint={t('plan.form.groups_hint')}
              items={lookups.groups}
              chosen={value.groupIds}
              max={AUDIENCE_MAX.groups}
              onChange={(groupIds) => set({ groupIds })}
              error={problem('group_ids', { max: AUDIENCE_MAX.groups })}
            />
            <Link href={PEOPLE_PATHS.groups} className="self-start text-sm text-primary underline-offset-4 hover:underline">
              {t('plan.form.groups_manage')}
            </Link>
          </div>
          <Field className="max-w-60" label={t('plan.form.months')} hint={t('plan.form.months_hint')} error={problem('min_service_months')}>
            {(control) => (
              <Input {...control} name="min_service_months" inputMode="numeric" dir="ltr" autoComplete="off" value={value.months} onChange={(event) => set({ months: event.target.value })} />
            )}
          </Field>
        </>
      ) : null}

      {value.mode === 'all' ? null : (
        <PeoplePick
          label={t(value.mode === 'named' ? 'plan.form.named' : 'plan.form.added')}
          hint={t(value.mode === 'named' ? 'plan.form.named_hint' : 'plan.form.added_hint')}
          name="include"
          ids={value.include}
          taken={value.exclude}
          people={lookups.employees}
          truncated={lookups.employeesTruncated}
          error={problem('include', { max: AUDIENCE_MAX.people })}
          onChange={(include) => set({ include })}
        />
      )}
      <PeoplePick
        label={t('plan.form.excluded')}
        hint={t('plan.form.excluded_hint')}
        name="exclude"
        ids={value.exclude}
        taken={value.mode === 'all' ? [] : value.include}
        people={lookups.employees}
        truncated={lookups.employeesTruncated}
        error={problem('exclude', { max: AUDIENCE_MAX.people })}
        onChange={(exclude) => set({ exclude })}
      />
    </div>
  );
}
