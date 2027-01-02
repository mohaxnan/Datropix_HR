import { ArrowDownIcon, ArrowUpIcon, BotIcon, GripVerticalIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { isStaleVersion } from '@/modules/people/job/jobForm';
import {
  type ChainErrors,
  type ChainValues,
  MAX_STEPS,
  NAME_MAX,
  type StepValues,
  chainHasErrors,
  chainValues,
  conditionErrorPath,
  freePlace,
  pathsLeftWithout,
  moveItem,
  newStep,
  placeItem,
  serverFieldErrors,
  stepErrorPath,
  actorRefused,
  validateChain,
} from './approvalsForms';
import { approvalsApi } from './approvalsApi';
import {
  type Chain,
  FREE_STEPS,
  MANAGER_LEVELS,
  type OnTimeout,
  type StepActor,
  type StepRules,
  actorChoices,
  approvesWithoutPerson,
  isAutomaticActor,
  namedHead,
  noPersonAfter,
  silenceRefused,
  timeoutChoices,
  timeoutInForce,
} from './approvalsTypes';
import { actionErrorPath } from './afterActions';
import { AfterActionsEditor } from './designer/AfterActionsEditor';
import { ConditionsEditor } from './designer/ConditionsEditor';
import type { ConditionCatalogue } from './designer/conditionNames';
import { DepartmentHeadNotice } from './designer/DepartmentHeadNotice';
import { FormDialog, StepRulesNote, useChainName, usePersonLabel } from './approvalsUi';
import { MemberField, RoleField, useDirectory } from './pickers';
import { useApprovalsTranslation } from './useApprovalsTranslation';

const EMPTY_ERRORS: ChainErrors = { conditionRows: [], stepErrors: [], actionErrors: [] };

/** Add or edit an approval path: name, priority, active, condition rows (one AND/OR level), ordered steps, what follows the approval. */
export function ChainDialog({
  typeId,
  chain,
  existing,
  catalogue,
  rules = FREE_STEPS,
  binding = false,
  told = true,
  onClose,
  onSaved,
  onReload,
}: {
  typeId: string;
  chain: Chain | null;
  existing: readonly Chain[];
  /** What the conditions may ask about, by name. */
  catalogue: ConditionCatalogue;
  /** What the steps of the type may not say (money, an amount in the form, a decision of a person). */
  rules?: StepRules;
  /** The new-phone request (T-0242 S3-10): warn while the path lets the system approve it. */
  binding?: boolean;
  /** False: a type the employee concerned must not know of; no action names him. */
  told?: boolean;
  onClose: () => void;
  onSaved: (chain: Chain) => void;
  /** The path changed since the screen read it (409 STALE_VERSION): close and read the paths again. */
  onReload?: () => void;
}) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const { members, roles } = useDirectory();
  const [values, setValues] = useState<ChainValues>(() => {
    const stored = chainValues(chain, existing);
    return told ? stored : { ...stored, actions: stored.actions.map((action) => ({ ...action, subject: false })) };
  });
  const [errors, setErrors] = useState<ChainErrors>(EMPTY_ERRORS);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [moved, setMoved] = useState<string | null>(null);
  const [stale, setStale] = useState(false);
  const [dragged, setDragged] = useState<number | null>(null);

  const update = (patch: Partial<ChainValues>) => setValues((prev) => ({ ...prev, ...patch }));
  const setStep = (index: number, patch: Partial<StepValues>) =>
    update({ steps: values.steps.map((step, i) => (i === index ? { ...step, ...patch } : step)) });

  async function submit(): Promise<boolean> {
    setFailure(null);
    setStale(false);
    // A copy has the place of the path it was made from: published, it takes the nearest free one.
    const placed = chain && values.active ? { ...values, priority: String(freePlace(existing, chain)) } : values;
    const { errors: found, input } = validateChain(placed, { rules, saved: chain });
    setErrors(found);
    if (!input) return true;
    setSaving(true);
    // The version this dialog opened with (q573-1): a path someone else changed meanwhile is never overwritten.
    const outcome = await callApi(() =>
      chain ? approvalsApi.updateChain(client, chain.id, input, chain.version) : approvalsApi.createChain(client, typeId, input),
    );
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    if (isStaleVersion(outcome.failure.details)) {
      setStale(true);
      return true;
    }
    // Field errors: name / priority / steps / steps[i].<field>.
    const top = serverFieldErrors(outcome.failure.details, ['name', 'priority', 'steps'] as const, {
      'priority:DUPLICATE': 'approvals:chains.priorityTaken',
      'priority:OUT_OF_RANGE': 'approvals:chains.priorityInvalid',
      'steps:INVALID_LENGTH': 'approvals:chains.needStep',
    });
    const stepErrors = values.steps.map(() => ({}) as ChainErrors['stepErrors'][number]);
    for (const detail of outcome.failure.details) {
      const at = stepErrorPath(detail.field);
      if (!at || !stepErrors[at.index]) continue;
      const step = values.steps[at.index]!;
      // A refused step kind (or any error of a step the system decides) is said on the kind itself: its other fields are hidden.
      const onKind = isAutomaticActor(step.actor) || (at.field === 'actor' && detail.code === 'NOT_ALLOWED_FOR_MONEY');
      const field = onKind ? 'actor' : at.field === 'actor' || at.field === 'membership_id' ? 'membership_id' : at.field;
      const key =
        field === 'reassign_to_membership_id'
          ? 'reassign_to'
          : (['actor', 'membership_id', 'role_code', 'manager_level', 'sla_days', 'on_timeout', 'if_no_actor'] as const).find((f) => f === field);
      const target = key ?? (step.actor === 'ROLE' ? 'role_code' : step.actor === 'DIRECT_MANAGER' ? 'manager_level' : 'membership_id');
      stepErrors[at.index]![target] =
        detail.code === 'NOT_FOUND'
          ? target === 'membership_id' || target === 'reassign_to'
            ? 'approvals:chains.left.unnamed'
            : 'approvals:form.notFound'
          : detail.code === 'FIELDS_DO_NOT_MATCH_ACTOR'
            ? 'approvals:chains.actorMismatch'
            : detail.code === 'NOT_ALLOWED_FOR_MONEY'
              ? target === 'actor'
                ? actorRefused(rules)
                : target === 'on_timeout'
                  ? 'approvals:chains.silence.refusedAny'
                  : 'approvals:chains.moneyNotAllowed'
              : detail.code === 'NOT_ON_LAST_STEP'
                ? 'approvals:chains.silence.refusedLast'
                : 'approvals:form.invalid';
    }
    const actionErrors = values.actions.map(() => ({}) as ChainErrors['actionErrors'][number]);
    for (const { field, code } of outcome.failure.details) {
      const at = actionErrorPath(field);
      if (!at || !actionErrors[at.index]) continue;
      actionErrors[at.index]![at.field] =
        code === 'NOT_FOUND' ? 'approvals:chains.after.refusedTo' : at.field === 'to' && code === 'REQUIRED' ? 'approvals:chains.after.needTo' : 'approvals:form.invalid';
    }
    // A conflict on priority comes back as 409 with the field.
    const next: ChainErrors = { ...top, conditionRows: conditionRowErrors(values, outcome.failure.details), stepErrors, actionErrors };
    setErrors(next);
    setFailure(outcome.failure);
    return chainHasErrors(next);
  }

  const chainName = useChainName();
  const takesAll = values.active && values.condition.kind === 'simple' && values.condition.rows.length === 0;
  const leftWithout = takesAll ? pathsLeftWithout(existing, chain, chain ? freePlace(existing, chain) : Number(values.priority)) : [];

  return (
    <FormDialog
      wide
      title={chain ? t('chains.formTitleEdit', { name: chainName(chain.name) }) : t('chains.formTitleNew')}
      description={t('chains.appliesNew')}
      saving={saving}
      failure={failure}
      hasErrors={chainHasErrors(errors)}
      onClose={onClose}
      onSubmit={submit}
    >
      {stale ? (
        <InlineMessage tone="warning" role="alert">
          {t('chains.staleEdit')}{' '}
          {onReload ? (
            <Button type="button" size="sm" variant="outline" onClick={onReload}>
              {t('chains.order.reload')}
            </Button>
          ) : null}
        </InlineMessage>
      ) : null}
      <Field label={t('chains.field.name')} required error={errors.name ? t(errors.name) : undefined}>
        {(control) => (
          <Input {...control} name="name" maxLength={NAME_MAX} value={values.name === chain?.name ? chainName(values.name) : values.name} onChange={(e) => update({ name: e.target.value })} />
        )}
      </Field>
      {/* The order is changed with the arrows of the paths list; the number underneath is never asked for (G10). */}
      {chain ? null : <p className="text-xs text-muted-foreground">{t('chains.order.newFirst')}</p>}
      {errors.priority ? (
        <p className="text-xs font-medium text-danger-fg" role="alert">
          {t(errors.priority)}
        </p>
      ) : null}
      <ChainStateChoice active={values.active} onChange={(active) => update({ active })} />
      <div role="status">
        {leftWithout.length > 0 ? (
          <InlineMessage tone="warning">{t('chains.takesAll', { paths: leftWithout.map((other) => chainName(other.name)).join(t('rd.cond.separator')) })}</InlineMessage>
        ) : null}
      </div>

      <fieldset className="flex flex-col gap-3 rounded-card border border-border p-4">
        <legend className="px-1 text-sm font-semibold">{t('chains.condition')}</legend>
        <ConditionsEditor catalogue={catalogue} condition={values.condition} errors={errors.conditionRows} onChange={(condition) => update({ condition })} />
      </fieldset>

      <fieldset className="flex flex-col gap-3 rounded-card border border-border p-4">
        <legend className="px-1 text-sm font-semibold">{t('chains.steps')}</legend>
        <StepRulesNote rules={rules} />
        {binding && approvesWithoutPerson(values.steps) ? <InlineMessage tone="warning">{t('chains.bindingAuto')}</InlineMessage> : null}
        {errors.steps ? (
          <p className="text-xs font-medium text-danger-fg" role="alert">
            {t(errors.steps)}
          </p>
        ) : null}
        {values.steps.some((step) => step.actor === 'DEPARTMENT_HEAD') ? <DepartmentHeadNotice newTab /> : null}
        <div role="status" aria-live="polite" className="sr-only">
          {moved}
        </div>
        <ol className="flex flex-col gap-3">
          {values.steps.map((step, index) => (
            <li
              key={index}
              className={dragged === index ? 'opacity-60' : undefined}
              onDragOver={(event) => {
                if (dragged !== null) event.preventDefault();
              }}
              onDrop={(event) => {
                event.preventDefault();
                setDragged(null);
                if (dragged === null || dragged === index) return;
                update({ steps: placeItem(values.steps, dragged, index) });
                setErrors((prev) => ({ ...prev, stepErrors: placeItem(prev.stepErrors, dragged, index) }));
                setMoved(t('chains.moved', { n: index + 1 }));
              }}
            >
              <StepEditor
                onDragStart={() => setDragged(index)}
                onDragEnd={() => setDragged(null)}
                n={index + 1}
                step={step}
                total={values.steps.length}
                rules={rules}
                silent={noPersonAfter(values.steps, index)}
                people={chain?.people ?? []}
                errors={errors.stepErrors[index]}
                members={members}
                roles={roles}
                onChange={(patch) => setStep(index, patch)}
                onMove={(delta) => {
                  update({ steps: moveItem(values.steps, index, delta) });
                  setErrors((prev) => ({ ...prev, stepErrors: moveItem(prev.stepErrors, index, delta) }));
                  setMoved(t('chains.moved', { n: index + 1 + delta }));
                }}
                onRemove={() => {
                  update({ steps: values.steps.filter((_, i) => i !== index) });
                  setErrors((prev) => ({ ...prev, stepErrors: prev.stepErrors.filter((_, i) => i !== index) }));
                }}
              />
            </li>
          ))}
        </ol>
        {values.steps.length < MAX_STEPS ? (
          <Button type="button" variant="outline" size="sm" className="self-start" onClick={() => update({ steps: [...values.steps, newStep()] })}>
            <PlusIcon aria-hidden="true" />
            {t('chains.addStep')}
          </Button>
        ) : null}
      </fieldset>
      <AfterActionsEditor
        actions={values.actions}
        errors={errors.actionErrors}
        people={chain?.people ?? []}
        members={members}
        roles={roles}
        told={told}
        onChange={(actions, removed) => {
          update({ actions });
          if (removed !== undefined) setErrors((prev) => ({ ...prev, actionErrors: prev.actionErrors.filter((_, i) => i !== removed) }));
        }}
      />
    </FormDialog>
  );
}

/** What the server refused in the conditions, at the row and the field it names. */
function conditionRowErrors(values: ChainValues, details: ApiFailure['details']): ChainErrors['conditionRows'] {
  if (values.condition.kind !== 'simple') return [];
  const rows = values.condition.rows.map(() => ({}) as ChainErrors['conditionRows'][number]);
  for (const { field, code } of details) {
    if (field === 'condition' && code === 'GROUP_NOT_FOUND') {
      values.condition.rows.forEach((row, index) => {
        if (row.field === 'employee.group_ids') rows[index]!.value = 'approvals:rd.cond.refused.group';
      });
    }
    const at = conditionErrorPath(field);
    if (at && rows[at.row]) rows[at.row]![at.part] = `approvals:rd.cond.refused.${at.part}`;
  }
  return rows;
}

/** Draft (saved, never used for a request) or published (new requests take it) — G11. */
function ChainStateChoice({ active, onChange }: { active: boolean; onChange: (active: boolean) => void }) {
  const { t } = useApprovalsTranslation();
  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="text-sm font-medium">{t('chains.state.legend')}</legend>
      {([false, true] as const).map((value) => (
        <label key={String(value)} className="flex min-h-(--control-height) items-start gap-2 text-sm">
          <input type="radio" name="chain-state" className="mt-1 size-4 accent-primary" checked={active === value} onChange={() => onChange(value)} />
          <span className="flex flex-col">
            <span className="font-medium">{t(value ? 'chains.state.published' : 'chains.state.draft')}</span>
            <span className="text-xs text-muted-foreground">{t(value ? 'chains.state.publishedHint' : 'chains.state.draftHint')}</span>
          </span>
        </label>
      ))}
    </fieldset>
  );
}

function StepEditor({
  n,
  step,
  total,
  rules,
  silent,
  people,
  errors,
  members,
  roles,
  onChange,
  onMove,
  onRemove,
  onDragStart,
  onDragEnd,
}: {
  n: number;
  step: StepValues;
  total: number;
  rules: StepRules;
  /** No person decides after this step. */
  silent: boolean;
  /** Whom the stored path names. */
  people: Chain['people'];
  errors?: ChainErrors['stepErrors'][number];
  members: Parameters<typeof MemberField>[0]['members'];
  roles: Parameters<typeof RoleField>[0]['roles'];
  onChange: (patch: Partial<StepValues>) => void;
  onMove: (delta: -1 | 1) => void;
  onRemove: () => void;
  onDragStart: () => void;
  onDragEnd: () => void;
}) {
  const { t } = useApprovalsTranslation();
  const error = (field: keyof NonNullable<typeof errors>) => (errors?.[field] ? t(errors[field]!) : undefined);
  const last = n === total;
  const automatic = isAutomaticActor(step.actor);
  // A time limit that does nothing on this step is shown as what happens instead, and says so; the choice itself is kept,
  // so a step that is moved back has it again.
  const refused = silenceRefused(step.on_timeout, silent, rules);
  const timeout = timeoutInForce(step.on_timeout, silent, rules);
  // A stored step kind that is no longer offered stays visible (the server then names it), never silently changed.
  const offered = actorChoices(rules);
  const actors = offered.includes(step.actor) ? offered : [...offered, step.actor];
  // T-0236: each head kind explains whom it means and what happens when there is nobody.
  const headKind = namedHead(step.actor);
  const person = usePersonLabel();
  /** He can take no step any more: another one has to be chosen before the path is saved. */
  const left = (membershipId: string) => {
    const known = people.find((one) => one.membership_id === membershipId);
    if (!known || known.active) return undefined;
    return known.person ? t('chains.left.named', { name: person(known.person) }) : t('chains.left.unnamed');
  };
  return (
    <fieldset className="flex flex-col gap-3 rounded-input border border-border p-3">
      <legend className="px-1 text-sm font-medium">{t('chains.step', { n })}</legend>
      <div className="flex flex-wrap items-center justify-end gap-1">
        {/* For the mouse only; the arrows do the same with the keyboard. The handle alone is dragged, so text in the fields can be marked. */}
        <span
          aria-hidden="true"
          data-drag-step={n}
          draggable={total > 1}
          onDragStart={(event) => {
            event.dataTransfer.effectAllowed = 'move';
            event.dataTransfer.setData('text/plain', String(n));
            onDragStart();
          }}
          onDragEnd={onDragEnd}
          className={total > 1 ? 'me-auto hidden cursor-grab p-1 text-muted-foreground sm:block' : 'hidden'}
        >
          <GripVerticalIcon className="size-4" />
        </span>
        {/* Vertical arrows: earlier / later step — not mirrored in RTL (ux/05 §2). */}
        <Button type="button" variant="ghost" size="icon" aria-label={t('chains.moveUp', { n })} disabled={n === 1} onClick={() => onMove(-1)}>
          <ArrowUpIcon aria-hidden="true" />
        </Button>
        <Button type="button" variant="ghost" size="icon" aria-label={t('chains.moveDown', { n })} disabled={n === total} onClick={() => onMove(1)}>
          <ArrowDownIcon aria-hidden="true" />
        </Button>
        <Button type="button" variant="ghost" size="icon" aria-label={t('chains.removeStep', { n })} disabled={total === 1} onClick={onRemove}>
          <Trash2Icon aria-hidden="true" />
        </Button>
      </div>
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <Field
          label={t('chains.stepActor')}
          hint={headKind ? t(`chains.actorHint.${headKind}`) : rules.silence === 'money' ? t('chains.moneyNoAutoApproveHint') : rules.person ? t(rules.rejects ? 'chains.personDecidesHint' : 'chains.personApprovesHint') : undefined}
          error={error('actor')}
        >
          {(control) => (
            <Select {...control} name={`step-actor-${n}`} value={step.actor} onChange={(e) => onChange({ actor: e.target.value as StepActor })}>
              {actors.map((actor) => (
                <option key={actor} value={actor}>
                  {t(`actor.${actor}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        {step.actor === 'DIRECT_MANAGER' ? (
          <Field label={t('chains.managerLevel')} hint={t('chains.managerLevelHint')} error={error('manager_level')}>
            {(control) => (
              <Select {...control} name={`step-level-${n}`} value={step.manager_level} onChange={(e) => onChange({ manager_level: e.target.value })}>
                {MANAGER_LEVELS.map((level) => (
                  <option key={level} value={String(level)}>
                    {t(`chains.managerLevelOption.${level}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        ) : step.actor === 'ROLE' ? (
          <RoleField name={`step-role-${n}`} value={step.role_code} onChange={(role_code) => onChange({ role_code })} roles={roles} error={error('role_code')} />
        ) : step.actor === 'PERSON' ? (
          <MemberField
            name={`step-person-${n}`}
            label={t('actor.PERSON')}
            value={step.membership_id}
            onChange={(membership_id) => onChange({ membership_id })}
            members={members}
            required
            error={error('membership_id') ?? left(step.membership_id)}
          />
        ) : (
          <div />
        )}
        {automatic ? (
          // The system decides the moment the step is reached: no time limit, nobody to miss.
          <p className="flex items-start gap-2 text-sm text-muted-foreground sm:col-span-2">
            <BotIcon className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
            <span>{t(step.actor === 'AUTO_APPROVE' ? 'chains.automatic.approve' : 'chains.automatic.reject')}</span>
          </p>
        ) : (
          <>
            <Field label={t('chains.sla')} hint={t('chains.slaHint')} error={error('sla_days')}>
              {(control) => (
                <Input {...control} name={`step-sla-${n}`} inputMode="numeric" dir="ltr" value={step.sla_days} onChange={(e) => onChange({ sla_days: e.target.value })} />
              )}
            </Field>
            <Field label={t('chains.onTimeout')} hint={silent && !rules.silence ? t('chains.silence.lastHint') : undefined} error={error('on_timeout')}>
              {(control) => (
                <Select {...control} name={`step-timeout-${n}`} value={timeout} onChange={(e) => onChange({ on_timeout: e.target.value as OnTimeout })}>
                  {timeoutChoices(rules, silent).map((choice) => (
                    <option key={choice} value={choice}>
                      {t(`timeout.${choice}`)}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
            {refused ? (
              <InlineMessage tone="warning" className="sm:col-span-2">
                {t('chains.silence.was', { choice: t(`timeout.${step.on_timeout}`), why: t(`chains.silence.why.${refused}`) })}
              </InlineMessage>
            ) : null}
            {step.on_timeout === 'REASSIGN' ? (
              <MemberField
                name={`step-reassign-${n}`}
                label={t('chains.reassignTo')}
                hint={t('chains.reassignHint')}
                value={step.reassign_to}
                onChange={(reassign_to) => onChange({ reassign_to })}
                members={members}
                required
                error={error('reassign_to') ?? left(step.reassign_to)}
              />
            ) : null}
            {/* The last step is never skipped (the server escalates it), so the choice is offered on the others only. */}
            {!last || step.if_no_actor === 'SKIP' ? (
              <Field
                label={t('chains.ifNoActor')}
                hint={
                  last
                    ? t('chains.ifNoActorLast')
                    : step.actor === 'DIRECT_MANAGER'
                      ? t('chains.ifNoActorManager')
                      : headKind
                        ? t(`chains.ifNoActorHead.${headKind}`)
                        : undefined
                }
                error={error('if_no_actor')}
              >
                {(control) => (
                  <Select
                    {...control}
                    name={`step-no-actor-${n}`}
                    value={step.if_no_actor}
                    onChange={(e) => onChange({ if_no_actor: e.target.value as StepValues['if_no_actor'] })}
                  >
                    <option value="ESCALATE">{t('chains.ifNoActorOption.ESCALATE')}</option>
                    <option value="SKIP">{t('chains.ifNoActorOption.SKIP')}</option>
                  </Select>
                )}
              </Field>
            ) : step.actor === 'DIRECT_MANAGER' ? (
              <p className="text-xs text-muted-foreground sm:col-span-2">{t('chains.ifNoActorManagerLast')}</p>
            ) : headKind ? (
              <p className="text-xs text-muted-foreground sm:col-span-2">{t(`chains.ifNoActorHeadLast.${headKind}`)}</p>
            ) : null}
          </>
        )}
      </div>
    </fieldset>
  );
}
