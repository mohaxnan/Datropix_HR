import { ArrowLeftIcon, ArrowRightIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import { ApiFailureState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { CheckboxField, FormDialog } from '@/modules/approvals/approvalsUi';
import { LeaveAudienceFields } from '@/modules/leave/LeaveAudienceFields';
import { audienceValuesOf, toLeaveAudience } from '@/modules/leave/leaveTypesModel';
import { DrawerForm } from '@/modules/payroll/run/SideDrawer';
import type { Categories } from './categories';
import { CategoryDialog } from './CategoryDialogs';
import { disciplineApi } from './disciplineApi';
import {
  EMPTY_TYPE_FORM,
  MAX_STEPS,
  MAX_SUSPENSION_DAYS,
  NAME_MAX,
  SERVER_CODE,
  type StepValues,
  type TypeFormErrors,
  type TypeFormValues,
  typeFormOf,
  validateType,
} from './disciplineModel';
import { PENALTY_KINDS, type PenaltyKind, type ViolationType } from './disciplineTypes';
import { usePenaltyLabel, useTypeName } from './disciplineUi';
import { codeFromName, differsFromLaw, isLawRule } from './ruleModel';
import type { Severities } from './severities';
import { useDisciplineTranslation } from './useDisciplineTranslation';

/** The server names a step as `penalties[3]…`. */
const STEP_FIELD = /^penalties(?:\[|\.)(\d+)/;

/**
 * Adds a rule of the company or changes one (T-0299): its words, severity, whom it applies to, and its 1 to 10 steps. A
 * step of a rule of the law is the law's or the company's own; the law's penalty stands beside it.
 */
export function RuleDrawer({
  type,
  categories,
  severities,
  step,
  onStep,
  onClose,
  onSaved,
  onRemoved,
}: {
  type: ViolationType | null;
  categories: Categories;
  severities: Severities;
  /** The rule before and the one after in the list as it is filtered; null at an end. */
  step: { previous: ViolationType | null; next: ViolationType | null };
  onStep: (type: ViolationType) => void;
  onClose: () => void;
  onSaved: (type: ViolationType) => void;
  onRemoved: (type: ViolationType) => void;
}) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const typeName = useTypeName();
  const [initial] = useState<TypeFormValues>(() => (type ? typeFormOf(type) : EMPTY_TYPE_FORM));
  const [values, setValues] = useState(initial);
  const [firstAudience] = useState(() => audienceValuesOf(type?.applies_to));
  const [audience, setAudience] = useState(firstAudience);
  const [monthsError, setMonthsError] = useState<string | undefined>();
  const [audienceFailure, setAudienceFailure] = useState<ApiFailure | null>(null);
  const [errors, setErrors] = useState<TypeFormErrors>({});
  /** The code follows the English name until somebody types one. */
  const [codeTyped, setCodeTyped] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [asking, setAsking] = useState<'reset' | 'remove' | 'category' | null>(null);
  const set = <K extends keyof TypeFormValues>(key: K, value: TypeFormValues[K]) => setValues((current) => ({ ...current, [key]: value }));
  const setStep = (index: number, change: Partial<StepValues>) =>
    setValues((current) => ({ ...current, steps: current.steps.map((item, at) => (at === index ? { ...item, ...change } : item)) }));
  const err = (key: keyof TypeFormErrors) => (errors[key] ? t(errors[key]!) : undefined);
  const unsaved = JSON.stringify([values, audience]) !== JSON.stringify([initial, firstAudience]);
  const law = type && isLawRule(type) ? (type.law_penalties ?? []) : [];

  async function submit() {
    const { errors: next, body } = validateType(values, { isNew: !type, law });
    const appliesTo = toLeaveAudience(audience);
    setErrors(next);
    setMonthsError(appliesTo === undefined ? t('rule.monthsInvalid') : undefined);
    if (!body || appliesTo === undefined) return true;
    setSaving(true);
    setFailure(null);
    setAudienceFailure(null);
    // Null would leave the audience as it is: everyone is the empty one.
    const whole = { ...body, applies_to: appliesTo ?? {} };
    const { code, ...change } = whole;
    const outcome = await callApi(() => (type ? disciplineApi.updateType(client, type.code, change) : disciplineApi.createType(client, { ...change, code })));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const fields: TypeFormErrors = {};
    for (const detail of outcome.failure.details) {
      const at = STEP_FIELD.exec(detail.field)?.[1];
      const key = at !== undefined ? (`step${Number(at)}` as const) : (['code', 'category', 'name_ar', 'name_en', 'severity'] as const).find((name) => name === detail.field);
      if (key) fields[key] = key === 'category' && detail.code === 'NOT_FOUND' ? 'table.error.category' : key === 'severity' && detail.code === 'INACTIVE' ? 'severities.inactive' : (SERVER_CODE[detail.code] ?? 'form.invalid');
    }
    setErrors(fields);
    const audienceRefused = outcome.failure.details.some(({ field }) => field.startsWith('applies_to'));
    if (audienceRefused) setAudienceFailure(outcome.failure);
    if (Object.keys(fields).length > 0) return true;
    if (!audienceRefused) setFailure(outcome.failure);
    return false;
  }

  return (
    <>
      <DrawerForm
        title={type ? t('table.editTitle') : t('table.addTitle')}
        description={type ? t(isLawRule(type) ? 'rule.fromLaw' : 'rule.fromCompany', { n: type.number ?? '' }) : t('table.dialogHint')}
        saving={saving}
        failure={failure}
        onClose={onClose}
        onSubmit={submit}
        submitLabel={t('rule.save')}
        unsaved={unsaved}
      >
        {type ? <RuleSteps step={step} blocked={unsaved} onStep={onStep} /> : null}
        <Field label={t('table.field.name_ar')} required error={err('name_ar')}>
          {(control) => <Input {...control} name="name_ar" dir="rtl" lang="ar" maxLength={NAME_MAX} value={values.name_ar} onChange={(event) => set('name_ar', event.target.value)} />}
        </Field>
        <Field label={t('table.field.name_en')} required error={err('name_en')}>
          {(control) => <Input {...control} name="name_en" dir="ltr" lang="en" maxLength={NAME_MAX} value={values.name_en} onChange={(event) => setValues((current) => ({ ...current, name_en: event.target.value, code: type || codeTyped ? current.code : codeFromName(event.target.value) }))} />}
        </Field>
        <Field label={t('table.field.code')} hint={type ? t('table.field.codeFixed') : t('table.field.codeHint')} required error={err('code')}>
          {(control) => <Input {...control} name="code" dir="ltr" disabled={!!type} value={values.code} onChange={(event) => {
            setCodeTyped(event.target.value !== '');
            set('code', event.target.value);
          }} />}
        </Field>
        <div className="flex flex-col gap-2">
          <Field label={t('table.field.category')} required error={err('category')}>
            {(control) => (
              <Select {...control} name="category" value={values.category} onChange={(event) => set('category', event.target.value)}>
                {type ? null : <option value="">{t('rule.chooseCategory')}</option>}
                {/* Its own one stands there also while the names are read. */}
                {[...new Set([...(type ? [type.category] : []), ...categories.items.map(({ code }) => code)])].map((code) => (
                  <option key={code} value={code}>
                    {categories.name(code)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          {categories.state.status === 'failed' ? <ApiFailureState failure={categories.state.failure} onRetry={categories.reload} /> : null}
          <div>
            <Button type="button" size="sm" variant="outline" onClick={() => setAsking('category')}>
              <PlusIcon aria-hidden="true" />
              {t('categories.add')}
            </Button>
          </div>
        </div>
        <CheckboxField name="active" label={t('table.field.active')} checked={values.active} onChange={(checked) => set('active', checked)} />

        <fieldset className="flex flex-col gap-3">
          <legend className="mb-1 text-sm font-semibold">{t('table.field.steps')}</legend>
          <p className="text-xs text-muted-foreground">{t('rule.lastCounts')}</p>
          {values.steps.map((one, index) => (
            <StepFields key={index} index={index} value={one} law={law[index]} error={err(`step${index}`)} onChange={(change) => setStep(index, change)} />
          ))}
          <div className="flex flex-wrap gap-2">
            {values.steps.length < MAX_STEPS ? (
              <Button
                type="button"
                size="sm"
                variant="outline"
                onClick={() => setValues((current) => ({ ...current, steps: [...current.steps, { kind: 'WRITTEN_WARNING', amount: '', law: law[current.steps.length] !== undefined }] }))}
              >
                <PlusIcon aria-hidden="true" />
                {t('rule.addStep')}
              </Button>
            ) : (
              <p className="text-xs text-muted-foreground">{t('rule.maxSteps', { max: MAX_STEPS })}</p>
            )}
            {values.steps.length > 1 ? (
              <Button
                type="button"
                size="sm"
                variant="outline"
                onClick={() => {
                  const last = values.steps.length - 1;
                  set('steps', values.steps.slice(0, last));
                  setErrors((current) => ({ ...current, [`step${last}`]: undefined }));
                }}
              >
                <Trash2Icon aria-hidden="true" />
                {t('rule.removeStep')}
              </Button>
            ) : null}
          </div>
        </fieldset>

        <Field label={t('severity.label')} hint={t(severities.state.status === 'failed' ? 'rule.severitiesFailed' : 'rule.severityHint')} error={err('severity')}>
          {(control) => (
            <Select {...control} name="severity" value={values.severity} onChange={(event) => set('severity', event.target.value)}>
              <option value="">{t('severity.none')}</option>
              {/* Its own one stands there also while the names are read. */}
              {type?.severity && !severities.items.some(({ code }) => code === type.severity) ? <option value={type.severity}>{severities.name(type.severity)}</option> : null}
              {severities.offered(type?.severity).map(({ code }) => (
                <option key={code} value={code}>
                  {severities.name(code)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <CheckboxField name="reason_required" label={t('rule.reasonRequired')} checked={values.reason_required} onChange={(checked) => set('reason_required', checked)} />
        <CheckboxField name="attachments_required" label={t('rule.filesRequired')} checked={values.attachments_required} onChange={(checked) => set('attachments_required', checked)} />
        <LeaveAudienceFields
          value={audience}
          onChange={(next) => {
            setAudience(next);
            setMonthsError(undefined);
            setAudienceFailure(null);
          }}
          monthsError={monthsError}
          failure={audienceFailure}
          legend={t('rule.appliesTo')}
          allLabel={t('rule.everyone')}
          fieldPrefix="applies_to"
          name="rule_audience_mode"
        />
        {type ? <p className="text-xs text-muted-foreground">{t('table.editNote')}</p> : null}
        {type && differsFromLaw(type) ? (
          <Button type="button" variant="outline" onClick={() => setAsking('reset')}>
            {t('rule.reset')}
          </Button>
        ) : null}
        {type?.source === 'OWN' ? (
          <Button type="button" variant="outline" className="text-danger-fg" onClick={() => setAsking('remove')}>
            <Trash2Icon aria-hidden="true" />
            {t('rule.remove')}
          </Button>
        ) : null}
      </DrawerForm>
      {asking === 'category' ? (
        <CategoryDialog
          category={null}
          onClose={() => setAsking(null)}
          onSaved={(added) => {
            categories.put(added);
            set('category', added.code);
            setAsking(null);
          }}
        />
      ) : null}
      {asking === 'reset' && type ? <ResetDialog type={type} onClose={() => setAsking(null)} onDone={onSaved} /> : null}
      {asking === 'remove' && type ? <RemoveDialog type={type} name={typeName(type)} onClose={() => setAsking(null)} onRemoved={onRemoved} onSwitchedOff={onSaved} /> : null}
    </>
  );
}

/** To the rule before and the one after. What is typed is not thrown away: save or close first. */
function RuleSteps({ step, blocked, onStep }: { step: { previous: ViolationType | null; next: ViolationType | null }; blocked: boolean; onStep: (type: ViolationType) => void }) {
  const { t } = useDisciplineTranslation();
  return (
    <div className="flex flex-wrap items-center gap-2">
      {(
        [
          ['previous', step.previous, ArrowLeftIcon],
          ['next', step.next, ArrowRightIcon],
        ] as const
      ).map(([key, to, Icon]) => (
        <Button key={key} type="button" size="sm" variant="outline" disabled={!to || blocked} onClick={() => to && onStep(to)}>
          {key === 'previous' ? <Icon className="rtl:rotate-180" aria-hidden="true" /> : null}
          {t(`rule.${key}`)}
          {key === 'next' ? <Icon className="rtl:rotate-180" aria-hidden="true" /> : null}
        </Button>
      ))}
      {blocked ? <span className="text-xs text-muted-foreground">{t('rule.saveFirst')}</span> : null}
    </div>
  );
}

/** One step: as the law has it, or the company's own penalty. */
function StepFields({
  index,
  value,
  law,
  error,
  onChange,
}: {
  index: number;
  value: StepValues;
  law: ViolationType['penalties'][number] | undefined;
  error?: string;
  onChange: (change: Partial<StepValues>) => void;
}) {
  const { t } = useDisciplineTranslation();
  const penaltyLabel = usePenaltyLabel();
  const n = index + 1;
  const time = t(`occurrence.${n}`);
  return (
    <fieldset className="flex flex-col gap-3 rounded-card border border-border p-3">
      <legend className="px-1 text-sm font-medium">{time}</legend>
      {law ? (
        <div className="flex flex-col gap-1">
          {([true, false] as const).map((asLaw) => (
            <label key={String(asLaw)} className="flex min-h-(--control-height) items-center gap-2 text-sm">
              <input type="radio" name={`step${index}_source`} className="size-4 accent-primary" checked={value.law === asLaw} onChange={() => onChange({ law: asLaw })} />
              {asLaw ? t('rule.asLaw', { penalty: penaltyLabel(law) }) : t('rule.own')}
            </label>
          ))}
        </div>
      ) : null}
      {value.law && law ? null : (
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label={t('rule.penalty', { n })} error={value.kind === 'DEDUCTION' || value.kind === 'SUSPENSION' ? undefined : error}>
            {(control) => (
              <Select {...control} name={`step${index}_kind`} value={value.kind} onChange={(event) => onChange({ kind: event.target.value as PenaltyKind, amount: '' })}>
                {PENALTY_KINDS.map((kind) => (
                  <option key={kind} value={kind}>
                    {t(`penaltyKind.${kind}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          {value.kind === 'DEDUCTION' || value.kind === 'SUSPENSION' ? (
            <Field
              label={value.kind === 'DEDUCTION' ? t('table.field.percent', { n }) : t('table.field.days', { n })}
              hint={value.kind === 'DEDUCTION' ? t('table.field.percentHint') : t('table.field.daysHint', { max: MAX_SUSPENSION_DAYS })}
              required
              error={error}
            >
              {(control) => (
                <Input {...control} name={`step${index}_amount`} inputMode="decimal" dir="ltr" value={value.amount} onChange={(event) => onChange({ amount: event.target.value })} />
              )}
            </Field>
          ) : null}
        </div>
      )}
    </fieldset>
  );
}

/** All steps as the law has them again; the company's own ones are gone. */
function ResetDialog({ type, onClose, onDone }: { type: ViolationType; onClose: () => void; onDone: (type: ViolationType) => void }) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const penaltyLabel = usePenaltyLabel();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => disciplineApi.resetType(client, type.code));
    setSaving(false);
    if (outcome.ok) onDone(outcome.data);
    else setFailure(outcome.failure);
    return false;
  }
  return (
    <FormDialog title={t('rule.reset')} description={t('rule.resetHint')} saving={saving} failure={failure} hasErrors={false} onClose={onClose} onSubmit={submit} submitLabel={t('rule.resetSubmit')}>
      <ol className="flex flex-col gap-1 text-sm">
        {(type.law_penalties ?? []).map((penalty, index) => (
          <li key={index}>
            {t(`occurrence.${index + 1}`)}: {penaltyLabel(penalty)}
          </li>
        ))}
      </ol>
    </FormDialog>
  );
}

/** Takes away a rule the company added. One that a violation or a report names stays, and can be switched off instead. */
function RemoveDialog({
  type,
  name,
  onClose,
  onRemoved,
  onSwitchedOff,
}: {
  type: ViolationType;
  name: string;
  onClose: () => void;
  onRemoved: (type: ViolationType) => void;
  onSwitchedOff: (type: ViolationType) => void;
}) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const [inUse, setInUse] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  async function submit() {
    setSaving(true);
    setFailure(null);
    if (inUse) {
      const off = await callApi(() => disciplineApi.switchType(client, type.code, false));
      setSaving(false);
      if (off.ok) onSwitchedOff(off.data);
      else setFailure(off.failure);
      return false;
    }
    const outcome = await callApi(() => disciplineApi.deleteType(client, type.code));
    setSaving(false);
    // Somebody else deleted it meanwhile: it is gone as asked.
    if (outcome.ok || outcome.failure.code === 'NOT_FOUND') onRemoved(type);
    else if (outcome.failure.details.some(({ code }) => code === 'IN_USE')) setInUse(true);
    else setFailure(outcome.failure);
    return false;
  }
  return (
    <FormDialog
      title={t('rule.removeTitle', { name })}
      description={t('rule.removeHint')}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(inUse ? 'rule.switchOffInstead' : 'rule.removeSubmit')}
      submitVariant={inUse ? 'default' : 'destructive'}
      hideSubmit={inUse && !type.active}
    >
      {inUse ? (
        <InlineMessage tone="warning" role="alert">
          {t(type.active ? 'rule.inUse' : 'rule.inUseOff')}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}
