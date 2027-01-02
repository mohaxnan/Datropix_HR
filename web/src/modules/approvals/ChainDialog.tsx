import { ArrowDownIcon, ArrowUpIcon, BotIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { isStaleVersion } from '@/modules/people/job/jobForm';
import {
  type ChainErrors,
  type ChainValues,
  type ConditionOp,
  type ConditionRow,
  MAX_STEPS,
  NAME_MAX,
  type StepValues,
  chainHasErrors,
  chainValues,
  moveItem,
  newStep,
  opTakesValue,
  serverFieldErrors,
  stepErrorPath,
  validateChain,
} from './approvalsForms';
import { approvalsApi } from './approvalsApi';
import {
  type Chain,
  type FormField,
  MANAGER_LEVELS,
  type OnTimeout,
  type StepActor,
  actorChoices,
  approvesWithoutPerson,
  isAutomaticActor,
  timeoutChoices,
} from './approvalsTypes';
import { ConditionFieldPicker, ConditionValueInput, allowedOps } from './designer/conditionInputs';
import { DepartmentHeadNotice } from './designer/DepartmentHeadNotice';
import { FormDialog, useChainName } from './approvalsUi';
import { MemberField, RoleField, useDirectory } from './pickers';
import { useApprovalsTranslation } from './useApprovalsTranslation';

const EMPTY_ERRORS: ChainErrors = { conditionRows: [], stepErrors: [] };

/** Add or edit an approval path: name, priority, active, condition rows (one AND/OR level), ordered steps. */
export function ChainDialog({
  typeId,
  chain,
  existing,
  formFields = [],
  money = false,
  binding = false,
  onClose,
  onSaved,
  onReload,
}: {
  typeId: string;
  chain: Chain | null;
  existing: readonly Chain[];
  /** Saved form fields usable in conditions (the designer): picked by name instead of typing `request.f2`. */
  formFields?: readonly FormField[];
  /** Payroll, loans, end of service (T-0160): no step choice that lets the clock approve. */
  money?: boolean;
  /** The new-phone request (T-0242 S3-10): warn while the path lets the system approve it. */
  binding?: boolean;
  onClose: () => void;
  onSaved: (chain: Chain) => void;
  /** The path changed since the screen read it (409 STALE_VERSION): close and read the paths again. */
  onReload?: () => void;
}) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const { members, roles } = useDirectory();
  const [values, setValues] = useState<ChainValues>(() => chainValues(chain, existing));
  const [errors, setErrors] = useState<ChainErrors>(EMPTY_ERRORS);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [moved, setMoved] = useState<string | null>(null);
  const [stale, setStale] = useState(false);

  const update = (patch: Partial<ChainValues>) => setValues((prev) => ({ ...prev, ...patch }));
  const setStep = (index: number, patch: Partial<StepValues>) =>
    update({ steps: values.steps.map((step, i) => (i === index ? { ...step, ...patch } : step)) });

  async function submit(): Promise<boolean> {
    setFailure(null);
    setStale(false);
    const { errors: found, input } = validateChain(values, { money });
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
      const key = (['actor', 'membership_id', 'role_code', 'manager_level', 'sla_days', 'on_timeout', 'reassign_to_membership_id', 'if_no_actor'] as const).find((f) => f === field);
      const target = key ?? (step.actor === 'ROLE' ? 'role_code' : step.actor === 'DIRECT_MANAGER' ? 'manager_level' : 'membership_id');
      stepErrors[at.index]![target] =
        detail.code === 'NOT_FOUND'
          ? 'approvals:form.notFound'
          : detail.code === 'FIELDS_DO_NOT_MATCH_ACTOR'
            ? 'approvals:chains.actorMismatch'
            : detail.code === 'NOT_ALLOWED_FOR_MONEY'
              ? target === 'actor'
                ? 'approvals:chains.moneyNoAutoApprove'
                : 'approvals:chains.moneyNotAllowed'
              : 'approvals:form.invalid';
    }
    // A conflict on priority comes back as 409 with the field.
    const next: ChainErrors = { ...top, conditionRows: [], stepErrors };
    setErrors(next);
    setFailure(outcome.failure);
    return chainHasErrors(next);
  }

  const chainName = useChainName();
  const condition = values.condition;
  const setRows = (rows: ConditionRow[]) => update({ condition: { kind: 'simple', join: condition.kind === 'simple' ? condition.join : 'all', rows } });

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

      <fieldset className="flex flex-col gap-3 rounded-card border border-border p-4">
        <legend className="px-1 text-sm font-semibold">{t('chains.condition')}</legend>
        {condition.kind === 'complex' ? (
          <>
            <InlineMessage tone="info">{t('chains.complexCondition')}</InlineMessage>
            <pre dir="ltr" className="overflow-x-auto rounded-input bg-muted p-3 text-xs">
              {JSON.stringify(condition.raw, null, 2)}
            </pre>
            <Button type="button" variant="outline" size="sm" className="self-start" onClick={() => update({ condition: { kind: 'simple', join: 'all', rows: [] } })}>
              {t('chains.clearCondition')}
            </Button>
          </>
        ) : (
          <>
            {condition.rows.length === 0 ? <p className="text-sm text-muted-foreground">{t('chains.noCondition')}</p> : null}
            {condition.rows.length > 1 ? (
              <Field label={t('chains.join')}>
                {(control) => (
                  <Select
                    {...control}
                    name="join"
                    value={condition.join}
                    onChange={(e) => update({ condition: { ...condition, join: e.target.value as 'all' | 'any' } })}
                  >
                    <option value="all">{t('chains.joinAll')}</option>
                    <option value="any">{t('chains.joinAny')}</option>
                  </Select>
                )}
              </Field>
            ) : null}
            {condition.rows.map((row, index) => (
              <ConditionRowEditor
                key={index}
                n={index + 1}
                row={row}
                formFields={formFields}
                errors={errors.conditionRows[index]}
                onChange={(patch) => setRows(condition.rows.map((r, i) => (i === index ? { ...r, ...patch } : r)))}
                onRemove={() => setRows(condition.rows.filter((_, i) => i !== index))}
              />
            ))}
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="self-start"
              onClick={() => setRows([...condition.rows, { field: 'request.', op: 'eq', value: '' }])}
            >
              <PlusIcon aria-hidden="true" />
              {t('chains.addCondition')}
            </Button>
          </>
        )}
      </fieldset>

      <fieldset className="flex flex-col gap-3 rounded-card border border-border p-4">
        <legend className="px-1 text-sm font-semibold">{t('chains.steps')}</legend>
        {money ? <InlineMessage tone="info">{t('chains.moneyNote')}</InlineMessage> : null}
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
            <li key={index}>
              <StepEditor
                n={index + 1}
                step={step}
                total={values.steps.length}
                money={money}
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
    </FormDialog>
  );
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

function ConditionRowEditor({
  n,
  row,
  formFields,
  errors,
  onChange,
  onRemove,
}: {
  n: number;
  row: ConditionRow;
  formFields: readonly FormField[];
  errors?: { field?: string; value?: string };
  onChange: (patch: Partial<ConditionRow>) => void;
  onRemove: () => void;
}) {
  const { t } = useApprovalsTranslation();
  const known = formFields.find((field) => `request.${field.key}` === row.field) ?? null;
  const ops = allowedOps(known);
  return (
    <fieldset className="flex flex-col gap-2 rounded-input border border-border p-3">
      <legend className="px-1 text-xs font-medium text-muted-foreground">{t('chains.conditionRow', { n })}</legend>
      <div className="grid grid-cols-1 items-start gap-2 sm:grid-cols-3">
      {formFields.length > 0 ? (
        <ConditionFieldPicker
          n={n}
          value={row.field}
          formFields={formFields}
          error={errors?.field ? t(errors.field) : undefined}
          onChange={(field) => {
            const next = formFields.find((candidate) => `request.${candidate.key}` === field) ?? null;
            const nextOps = allowedOps(next);
            onChange({ field, value: '', op: nextOps.includes(row.op) ? row.op : nextOps[0]! });
          }}
        />
      ) : (
        <Field label={t('chains.conditionField')} hint={n === 1 ? t('chains.conditionFieldHint') : undefined} error={errors?.field ? t(errors.field) : undefined}>
          {(control) => <Input {...control} name={`condition-field-${n}`} dir="ltr" autoComplete="off" value={row.field} onChange={(e) => onChange({ field: e.target.value })} />}
        </Field>
      )}
      <Field label={t('chains.conditionOp')}>
        {(control) => (
          <Select {...control} name={`condition-op-${n}`} value={row.op} onChange={(e) => onChange({ op: e.target.value as ConditionOp })}>
            {(ops.includes(row.op) ? ops : [row.op, ...ops]).map((op) => (
              <option key={op} value={op}>
                {t(`chains.op.${op}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {opTakesValue(row.op) ? (
        known ? (
          <ConditionValueInput n={n} field={known} op={row.op} value={row.value} error={errors?.value ? t(errors.value) : undefined} onChange={(value) => onChange({ value })} />
        ) : (
          <Field label={t('chains.conditionValue')} hint={n === 1 ? t('chains.conditionValueHint') : undefined} error={errors?.value ? t(errors.value) : undefined}>
            {(control) => <Input {...control} name={`condition-value-${n}`} autoComplete="off" value={row.value} onChange={(e) => onChange({ value: e.target.value })} />}
          </Field>
        )
      ) : null}
      </div>
      <Button type="button" variant="ghost" size="sm" className="self-end" aria-label={t('chains.removeCondition', { n })} onClick={onRemove}>
        <Trash2Icon aria-hidden="true" />
      </Button>
    </fieldset>
  );
}

function StepEditor({
  n,
  step,
  total,
  money,
  errors,
  members,
  roles,
  onChange,
  onMove,
  onRemove,
}: {
  n: number;
  step: StepValues;
  total: number;
  money: boolean;
  errors?: ChainErrors['stepErrors'][number];
  members: Parameters<typeof MemberField>[0]['members'];
  roles: Parameters<typeof RoleField>[0]['roles'];
  onChange: (patch: Partial<StepValues>) => void;
  onMove: (delta: -1 | 1) => void;
  onRemove: () => void;
}) {
  const { t } = useApprovalsTranslation();
  const error = (field: keyof NonNullable<typeof errors>) => (errors?.[field] ? t(errors[field]!) : undefined);
  const last = n === total;
  const automatic = isAutomaticActor(step.actor);
  // A stored choice that is no longer offered stays visible (the server then names it), never silently changed.
  const allowed = timeoutChoices(money, last);
  const timeouts = allowed.includes(step.on_timeout) ? allowed : [...allowed, step.on_timeout];
  const offered = actorChoices(money);
  const actors = offered.includes(step.actor) ? offered : [...offered, step.actor];
  // T-0236: the two new head kinds explain whom they mean and what happens when there is nobody.
  const headKind = step.actor === 'MAIN_DEPARTMENT_HEAD' || step.actor === 'BRANCH_MANAGER' ? step.actor : null;
  return (
    <fieldset className="flex flex-col gap-3 rounded-input border border-border p-3">
      <legend className="px-1 text-sm font-medium">{t('chains.step', { n })}</legend>
      <div className="flex flex-wrap justify-end gap-1">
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
          hint={headKind ? t(`chains.actorHint.${headKind}`) : money ? t('chains.moneyNoAutoApproveHint') : undefined}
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
            error={error('membership_id')}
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
            <Field label={t('chains.onTimeout')} error={error('on_timeout')}>
              {(control) => (
                <Select {...control} name={`step-timeout-${n}`} value={step.on_timeout} onChange={(e) => onChange({ on_timeout: e.target.value as OnTimeout })}>
                  {timeouts.map((timeout) => (
                    <option key={timeout} value={timeout}>
                      {t(`timeout.${timeout}`)}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
            {step.on_timeout === 'REASSIGN' ? (
              <MemberField
                name={`step-reassign-${n}`}
                label={t('chains.reassignTo')}
                value={step.reassign_to_membership_id}
                onChange={(reassign_to_membership_id) => onChange({ reassign_to_membership_id })}
                members={members}
                required
                error={error('reassign_to_membership_id')}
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
