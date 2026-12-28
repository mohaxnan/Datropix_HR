import { type ReactNode, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { CheckboxField, FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { tasksApi } from '../tasksApi';
import { useTasksTranslation } from '../useTasksTranslation';
import { RoleField } from './LineFields';
import { StepsEditor, errorsAt } from './StepsEditor';
import { scopeOf, useRequestSources } from './conditionSources';
import {
  CONDITION_MAX,
  ESCALATION_MAX,
  type LineDraft,
  NAME_MAX,
  REQUEST_APPROVED,
  type RuleDraft,
  type RuleErrors,
  type TaskEventDef,
  type TaskRule,
  defaultDays,
  draftOf,
  isStale,
  newLine,
  newRule,
  reconcile,
  serverRuleErrors,
  validateRule,
} from './ruleModel';
import type { RuleLookups } from './useRuleLookups';

/** The request type a new rule is written for. */
export interface RuleForType {
  code: string;
  name_ar: string;
  name_en: string;
}

/** Why a save was refused; a rule someone else changed meanwhile offers to load it again. */
export function RuleFailure({ failure, onReload, staleText }: { failure: ApiFailure; onReload: () => void; staleText?: string }) {
  const { t } = useTasksTranslation();
  if (!isStale(failure)) return <SaveFailureMessage failure={failure} />;
  return (
    <InlineMessage tone="warning" role="alert" className="mb-4">
      <span className="flex flex-wrap items-center justify-between gap-2">
        {staleText ?? t('rule.stale')}
        <Button type="button" size="sm" variant="outline" onClick={onReload}>
          {t('rule.reload')}
        </Button>
      </span>
    </InlineMessage>
  );
}

export function Group({ title, hint, children }: { title: string; hint?: string; children: ReactNode }) {
  return (
    <fieldset className="flex min-w-0 flex-col gap-3 rounded-card border border-border p-4">
      <legend className="px-1 text-sm font-semibold">{title}</legend>
      {hint ? <p className="text-sm text-muted-foreground">{hint}</p> : null}
      {children}
    </fieldset>
  );
}

export type Named = { id: string; name: string };

/** A tick list of names; a ticked id without a name stays, and can be removed. */
export function Choices({
  label,
  items,
  chosen,
  onChange,
  error,
  hint,
  max = CONDITION_MAX,
}: {
  label: string;
  /** `undefined` = still loading, `null` = could not load. */
  items: readonly Named[] | null | undefined;
  chosen: readonly string[];
  onChange: (ids: string[]) => void;
  error?: string;
  /** What ticking a name does. */
  hint?: string;
  max?: number;
}) {
  const { t } = useTasksTranslation();
  const missing = items ? chosen.filter((id) => !items.some((item) => item.id === id)) : [];
  return (
    <fieldset className="flex min-w-0 flex-col gap-1">
      <legend className="mb-1 text-sm font-medium">{label}</legend>
      {hint ? <p className="mb-1 text-xs text-muted-foreground">{hint}</p> : null}
      {items === undefined ? <p className="text-sm text-muted-foreground">{t('rule.names_loading')}</p> : null}
      {items === null ? <p className="text-sm text-muted-foreground">{t('rule.form.list_failed')}</p> : null}
      {items?.length === 0 ? <p className="text-sm text-muted-foreground">{t('rule.form.list_empty')}</p> : null}
      {items?.length ? (
        <div className="grid max-h-48 grid-cols-1 gap-x-4 overflow-y-auto rounded-input border border-border px-3 py-1 sm:grid-cols-2">
          {items.map((item) => (
            <label key={item.id} className="flex min-h-(--control-height) items-center gap-2 text-sm">
              <input
                type="checkbox"
                className="size-4 shrink-0 accent-primary"
                checked={chosen.includes(item.id)}
                disabled={!chosen.includes(item.id) && chosen.length >= max}
                onChange={(event) => onChange(event.target.checked ? [...chosen, item.id] : chosen.filter((id) => id !== item.id))}
              />
              {item.name}
            </label>
          ))}
        </div>
      ) : null}
      {missing.length > 0 ? (
        <p className="flex flex-wrap items-center gap-2 text-sm text-muted-foreground">
          {t('rule.names_missing', { count: missing.length })}
          <Button type="button" size="sm" variant="ghost" onClick={() => onChange(chosen.filter((id) => !missing.includes(id)))}>
            {t('rule.form.drop_missing')}
          </Button>
        </p>
      ) : null}
      {error ? <p className="text-xs font-medium text-danger-fg">{error}</p> : null}
    </fieldset>
  );
}

/**
 * A task rule (spec 11 §7): when · if · then the steps · when late. A new one from a request type is bound
 * to that type. The server checks everything again and names the field it refuses.
 */
export function RuleDialog({
  rule,
  events,
  lookups,
  forType,
  onClose,
  onReload,
  onSaved,
}: {
  rule: TaskRule | null;
  events: readonly TaskEventDef[];
  lookups: RuleLookups;
  forType?: RuleForType;
  onClose: () => void;
  onReload: () => void;
  onSaved: (rule: TaskRule) => void;
}) {
  const { t, i18n } = useTasksTranslation();
  const client = useApiClient();
  const pick = usePick();
  const [draft, setDraft] = useState<RuleDraft>(() => {
    if (rule) return draftOf(rule);
    const days = defaultDays(events, REQUEST_APPROVED);
    if (!forType) return newRule(REQUEST_APPROVED, days);
    return newRule(REQUEST_APPROVED, days, {
      typeCodes: [forType.code],
      nameAr: t('rule.form.default_name', { type: forType.name_ar, lng: 'ar' }).slice(0, NAME_MAX),
      nameEn: t('rule.form.default_name', { type: forType.name_en, lng: 'en' }).slice(0, NAME_MAX),
    });
  });
  // One step is written at a time; the others are read as sentences.
  const [openStep, setOpenStep] = useState<number | null>(() => (draft.lines.length === 1 ? draft.lines[0]!.key : null));
  const [errors, setErrors] = useState<RuleErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  const set = (patch: Partial<RuleDraft>) => setDraft((prev) => ({ ...prev, ...patch }));
  const setLines = (change: (lines: readonly LineDraft[]) => LineDraft[]) =>
    setDraft((prev) => ({ ...prev, lines: reconcile(prev.lines, change(prev.lines), lookups.templates) }));
  /** Errors are named by position, so they go when the positions change. */
  const reorder = (change: (lines: readonly LineDraft[]) => LineDraft[]) => {
    setErrors({});
    setLines(change);
  };
  const addStep = (after: number | null) => {
    const line = newLine(defaultDays(events, draft.eventCode), after);
    setDraft((prev) => ({ ...prev, lines: [...prev.lines, line] }));
    setOpenStep(line.key);
    // It comes at the end of the list, which may be out of sight.
    requestAnimationFrame(() => document.querySelector<HTMLElement>(`[name="title-${draft.lines.length}"]`)?.focus());
  };
  const oneType = draft.eventCode !== REQUEST_APPROVED || draft.typeCodes.length === 1;
  const request = useRequestSources(scopeOf(draft.eventCode, draft.typeCodes, lookups.types), { form: true, leaveTypes: true });
  const openFirstError = (found: RuleErrors) => {
    const line = draft.lines.find((_, index) => errorsAt(index, found));
    if (line) setOpenStep(line.key);
  };
  const message = (code: string | undefined, params: Record<string, unknown> = {}) =>
    code ? t(`rule.err.${code}`, { ...params, defaultValue: t('rule.err.INVALID_VALUE') }) : undefined;
  const err = (field: string, params?: Record<string, unknown>) => message(errors[field], params);
  const named = <T extends { name_ar: string; name_en: string }>(list: readonly T[] | null | undefined, id: (item: T) => string): Named[] | null | undefined =>
    list ? list.map((item) => ({ id: id(item), name: pick(item.name_ar, item.name_en) })) : (list as null | undefined);

  const open = events.filter((event) => event.available);
  const eventName = (code: string) => (i18n.exists(`rule.event.${code}`, { ns: 'tasks' }) ? t(`rule.event.${code}`) : t('rule.event_unknown'));
  const boundToType = !rule && !!forType;
  const shared = !!rule && !!forType && (rule.condition?.request_type_codes ?? []).length !== 1;

  async function submit(): Promise<boolean> {
    setFailure(null);
    const checked = validateRule(draft, rule?.version ?? null, {
      templates: lookups.templates,
      request: request.loading || request.failed ? null : new Map(request.sources.map((source) => [source.path, source.field.field_type])),
      sameScope:
        !!rule && rule.event_code === draft.eventCode && [...(rule.condition?.request_type_codes ?? [])].sort().join() === [...draft.typeCodes].sort().join(),
    });
    setErrors(checked.errors);
    openFirstError(checked.errors);
    const { input } = checked;
    if (!input) return true;
    setSaving(true);
    const outcome = await callApi(() => (rule ? tasksApi.updateRule(client, rule.id, input) : tasksApi.createRule(client, input)));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const refused = isStale(outcome.failure) ? {} : serverRuleErrors(outcome.failure);
    setErrors(refused);
    openFirstError(refused);
    setFailure(outcome.failure);
    return Object.keys(refused).length > 0;
  }

  return (
    <FormDialog
      title={t(rule ? 'rule.form.edit_title' : 'rule.form.new_title')}
      description={t('rule.new_only')}
      saving={saving}
      failure={null}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('rule.form.save')}
      wide
      stickyActions
    >
      {failure && Object.keys(errors).length === 0 ? <RuleFailure failure={failure} onReload={onReload} /> : null}
      {shared ? <InlineMessage tone="warning">{t('rule.form.shared')}</InlineMessage> : null}

      <Group title={t('rule.form.when')}>
        {rule || forType ? (
          <p className="text-sm">
            {eventName(draft.eventCode)}
            {boundToType ? ` · ${pick(forType.name_ar, forType.name_en)}` : null}
          </p>
        ) : (
          <Field label={t('rule.form.event')} hint={t('rule.form.event_hint')} error={err('event_code')} required>
            {(control) => (
              <Select
                {...control}
                name="event"
                value={draft.eventCode}
                onChange={(event) => set({ eventCode: event.target.value, ...(event.target.value === REQUEST_APPROVED ? {} : { typeCodes: [] }) })}
              >
                {open.map((event) => (
                  <option key={event.code} value={event.code}>
                    {eventName(event.code)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        )}
      </Group>

      <Group title={t('rule.form.if')} hint={t('rule.form.if_hint')}>
        {draft.eventCode === REQUEST_APPROVED && !boundToType ? (
          <Choices
            label={t('rule.form.types')}
            items={named(lookups.types, (type) => type.code)}
            chosen={draft.typeCodes}
            onChange={(typeCodes) => set({ typeCodes })}
            error={err('condition.request_type_codes')}
          />
        ) : null}
        <Choices
          label={t('rule.form.entities')}
          items={named(lookups.entities, (item) => item.id)}
          chosen={draft.entityIds}
          onChange={(entityIds) => set({ entityIds })}
          error={err('condition')}
        />
        <Choices label={t('rule.form.units')} items={named(lookups.units, (item) => item.id)} chosen={draft.unitIds} onChange={(unitIds) => set({ unitIds })} />
        <Field label={t('rule.form.amount')} hint={t('rule.form.amount_hint')} error={errors['condition.min_amount'] ? t('rule.err.amount') : undefined}>
          {(control) => (
            <Input
              {...control}
              name="min_amount"
              inputMode="decimal"
              dir="ltr"
              autoComplete="off"
              value={draft.minAmount}
              onChange={(event) => set({ minAmount: event.target.value })}
            />
          )}
        </Field>
      </Group>

      <Group title={t('rule.form.then')} hint={draft.lines.length > 1 && draft.lines.every((line) => line.after === null) ? t('rule.form.together') : undefined}>
        <StepsEditor
          lines={draft.lines}
          errors={errors}
          message={message}
          openStep={openStep}
          onOpenStep={setOpenStep}
          onChange={setLines}
          onReorder={reorder}
          onAdd={addStep}
          lookups={lookups}
          request={request}
          oneType={oneType}
        />
      </Group>

      <Group title={t('rule.form.late')} hint={t('rule.form.late_hint')}>
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
          <RoleField
            label={t('rule.form.late_role')}
            emptyLabel={t('rule.form.late_role_default')}
            value={draft.escalationRoleId}
            onChange={(escalationRoleId) => set({ escalationRoleId })}
            directory={lookups.directory}
            error={err('escalation_role_id')}
            name="escalation_role"
          />
          <Field label={t('rule.form.late_days')} hint={t('rule.form.late_days_hint')} error={err('escalation_days', { min: 1, max: ESCALATION_MAX })}>
            {(control) => (
              <Input
                {...control}
                name="escalation_days"
                inputMode="numeric"
                dir="ltr"
                autoComplete="off"
                value={draft.escalationDays}
                onChange={(event) => set({ escalationDays: event.target.value })}
              />
            )}
          </Field>
        </div>
      </Group>

      <Group title={t('rule.form.about')}>
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
          <Field label={t('rule.form.name_ar')} error={err('name_ar', { max: NAME_MAX })} required>
            {(control) => <Input {...control} name="name_ar" dir="rtl" autoComplete="off" value={draft.nameAr} onChange={(event) => set({ nameAr: event.target.value })} />}
          </Field>
          <Field label={t('rule.form.name_en')} error={err('name_en', { max: NAME_MAX })} required>
            {(control) => <Input {...control} name="name_en" dir="ltr" autoComplete="off" value={draft.nameEn} onChange={(event) => set({ nameEn: event.target.value })} />}
          </Field>
        </div>
        <CheckboxField name="reassign" label={t('rule.form.reassign')} checked={draft.reassignAllowed} onChange={(reassignAllowed) => set({ reassignAllowed })} />
        {open.some((event) => event.code === draft.eventCode) ? (
          <CheckboxField name="enabled" label={t('rule.form.enabled')} checked={draft.enabled} onChange={(enabled) => set({ enabled })} />
        ) : (
          <p className="text-sm text-muted-foreground">{t('rule.later_note')}</p>
        )}
      </Group>
    </FormDialog>
  );
}
