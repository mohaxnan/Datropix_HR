import { CircleMinusIcon, PencilIcon, PlusIcon, ScaleIcon, TriangleAlertIcon } from 'lucide-react';
import { useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge, CheckboxField, FormDialog, Ltr, Notice, TableRegion } from '@/modules/approvals/approvalsUi';
import { disciplineApi } from './disciplineApi';
import {
  EMPTY_TYPE_FORM,
  MAX_SUSPENSION_DAYS,
  NAME_MAX,
  SERVER_CODE,
  STEPS,
  type StepValues,
  type TypeFormErrors,
  type TypeFormValues,
  typeFormOf,
  validateType,
} from './disciplineModel';
import { PENALTY_KINDS, type PenaltyKind, type ViolationType } from './disciplineTypes';
import { tdClasses, thClasses, usePenaltyLabel, useTypeName } from './disciplineUi';
import { useDisciplineTranslation } from './useDisciplineTranslation';

/**
 * `/discipline/table` — the violations and penalties table (data, per the model work regulation):
 * the penalty of the 1st, 2nd, 3rd and 4th-and-later occurrence within 180 days. Everyone reads it;
 * HR admins add and edit types. Recorded violations keep the penalty they were recorded with.
 */
export function ViolationTypesPage() {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const typeName = useTypeName();
  const penaltyLabel = usePenaltyLabel();
  const { state, reload } = useApiLoad(() => disciplineApi.listTypes(client), [client]);
  const [editing, setEditing] = useState<ViolationType | 'new' | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const mayManage = can(PERMISSION.disciplineRuleManage);

  const caption = t('table.caption');
  const items = state.status === 'ready' ? state.data.items : [];
  const unverified = items.some((item) => item.needs_verification);
  return (
    <>
      <PageHeader
        title={t('table.title')}
        subtitle={t('table.subtitle')}
        actions={
          mayManage ? (
            <Button type="button" onClick={() => setEditing('new')}>
              <PlusIcon aria-hidden="true" />
              {t('table.add')}
            </Button>
          ) : null
        }
      />
      <Notice text={notice} />
      {unverified ? (
        <InlineMessage tone="warning" className="mb-4">
          {t('table.needsVerification')}
        </InlineMessage>
      ) : null}
      {state.status === 'loading' ? (
        <LoadingState lines={8} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : items.length === 0 ? (
        <EmptyState icon={ScaleIcon} title={t('table.emptyTitle')} description={t('table.empty')} />
      ) : (
        <TableRegion label={caption}>
          <table className="w-full text-sm">
            <caption className="sr-only">{caption}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}>{t('table.col.violation')}</th>
                {Array.from({ length: STEPS }, (_, index) => (
                  <th key={index} scope="col" className={thClasses}>
                    {t(`occurrence.${index + 1}`)}
                  </th>
                ))}
                {mayManage ? (
                  <th scope="col" className={thClasses}>
                    <span className="sr-only">{t('table.col.actions')}</span>
                  </th>
                ) : null}
              </tr>
            </thead>
            <tbody>
              {items.map((type) => (
                <tr key={type.id} className="border-t border-border">
                  <th scope="row" className={thClasses}>
                    {typeName(type)}
                    <span className="mt-1 flex flex-wrap items-center gap-1.5 text-xs font-normal text-muted-foreground">
                      <Ltr>{type.code}</Ltr>
                      <span aria-hidden="true">·</span>
                      {t(`category.${type.category}`, { defaultValue: type.category })}
                      {type.active ? null : (
                        <Badge tone="muted" icon={CircleMinusIcon}>
                          {t('table.inactive')}
                        </Badge>
                      )}
                      {type.needs_verification ? (
                        <Badge tone="warning" icon={TriangleAlertIcon}>
                          {t('table.verify')}
                        </Badge>
                      ) : null}
                    </span>
                  </th>
                  {Array.from({ length: STEPS }, (_, index) => {
                    const penalty = type.penalties[index] ?? type.penalties[type.penalties.length - 1];
                    return (
                      <td key={index} className={tdClasses}>
                        {penalty ? penaltyLabel(penalty) : '—'}
                      </td>
                    );
                  })}
                  {mayManage ? (
                    <td className={tdClasses}>
                      <Button type="button" size="sm" variant="outline" onClick={() => setEditing(type)}>
                        <PencilIcon aria-hidden="true" />
                        {t('table.edit')}
                        <span className="sr-only"> {typeName(type)}</span>
                      </Button>
                    </td>
                  ) : null}
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      )}
      <p className="mt-4 text-xs text-muted-foreground">{t('table.footnote')}</p>
      {editing ? (
        <TypeDialog
          type={editing === 'new' ? null : editing}
          onClose={() => setEditing(null)}
          onSaved={(saved) => {
            setEditing(null);
            setNotice(t('table.saved', { name: typeName(saved) }));
            reload();
          }}
        />
      ) : null}
    </>
  );
}

/** Add a violation type or edit one (the code is fixed once saved): names, section, active, 4 steps. */
function TypeDialog({ type, onClose, onSaved }: { type: ViolationType | null; onClose: () => void; onSaved: (type: ViolationType) => void }) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const [values, setValues] = useState<TypeFormValues>(() => (type ? typeFormOf(type) : EMPTY_TYPE_FORM));
  const [errors, setErrors] = useState<TypeFormErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const set = <K extends keyof TypeFormValues>(key: K, value: TypeFormValues[K]) => setValues((current) => ({ ...current, [key]: value }));
  const setStep = (index: number, step: Partial<StepValues>) =>
    setValues((current) => ({ ...current, steps: current.steps.map((item, i) => (i === index ? { ...item, ...step } : item)) }));
  const err = (key: keyof TypeFormErrors) => (errors[key] ? t(errors[key]!) : undefined);

  async function submit() {
    const { errors: next, body } = validateType(values, { isNew: !type });
    setErrors(next);
    if (!body) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() =>
      type
        ? disciplineApi.updateType(client, type.code, {
            category: body.category,
            name_ar: body.name_ar,
            name_en: body.name_en,
            active: body.active,
            penalties: body.penalties,
          })
        : disciplineApi.createType(client, body),
    );
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const fields: TypeFormErrors = {};
    for (const detail of outcome.failure.details) {
      const step = /^penalties\[?\.?(\d)/.exec(detail.field)?.[1];
      const key = (step !== undefined ? `step${step}` : detail.field) as keyof TypeFormErrors;
      if (['code', 'category', 'name_ar', 'name_en', 'step0', 'step1', 'step2', 'step3'].includes(key)) fields[key] = SERVER_CODE[detail.code] ?? 'form.invalid';
    }
    if (Object.keys(fields).length > 0) {
      setErrors(fields);
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={type ? t('table.editTitle') : t('table.addTitle')}
      description={t('table.dialogHint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      wide
    >
      <div className="grid gap-4 sm:grid-cols-2">
        <Field label={t('table.field.name_ar')} required error={err('name_ar')}>
          {(control) => <Input {...control} name="name_ar" dir="rtl" lang="ar" maxLength={NAME_MAX} value={values.name_ar} onChange={(event) => set('name_ar', event.target.value)} />}
        </Field>
        <Field label={t('table.field.name_en')} required error={err('name_en')}>
          {(control) => <Input {...control} name="name_en" dir="ltr" lang="en" maxLength={NAME_MAX} value={values.name_en} onChange={(event) => set('name_en', event.target.value)} />}
        </Field>
        <Field label={t('table.field.code')} hint={type ? t('table.field.codeFixed') : t('table.field.codeHint')} required error={err('code')}>
          {(control) => <Input {...control} name="code" dir="ltr" disabled={!!type} value={values.code} onChange={(event) => set('code', event.target.value)} />}
        </Field>
        <Field label={t('table.field.category')} hint={t('table.field.categoryHint')} required error={err('category')}>
          {(control) => <Input {...control} name="category" dir="ltr" list="discipline-categories" value={values.category} onChange={(event) => set('category', event.target.value.toUpperCase())} />}
        </Field>
      </div>
      <datalist id="discipline-categories">
        {['WORK_HOURS', 'WORK_ORGANISATION', 'BEHAVIOUR'].map((category) => (
          <option key={category} value={category}>
            {t(`category.${category}`)}
          </option>
        ))}
      </datalist>
      <fieldset className="flex flex-col gap-3">
        <legend className="mb-1 text-sm font-medium">{t('table.field.steps')}</legend>
        {values.steps.map((step, index) => (
          <div key={index} className="grid gap-3 sm:grid-cols-2">
            <Field label={t(`occurrence.${index + 1}`)} error={err(`step${index}` as keyof TypeFormErrors)}>
              {(control) => (
                <Select
                  {...control}
                  name={`step${index}_kind`}
                  value={step.kind}
                  onChange={(event) => setStep(index, { kind: event.target.value as PenaltyKind, amount: '' })}
                >
                  {PENALTY_KINDS.map((kind) => (
                    <option key={kind} value={kind}>
                      {t(`penaltyKind.${kind}`)}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
            {step.kind === 'DEDUCTION' || step.kind === 'SUSPENSION' ? (
              <Field
                label={step.kind === 'DEDUCTION' ? t('table.field.percent', { n: index + 1 }) : t('table.field.days', { n: index + 1 })}
                hint={step.kind === 'DEDUCTION' ? t('table.field.percentHint') : t('table.field.daysHint', { max: MAX_SUSPENSION_DAYS })}
                required
              >
                {(control) => (
                  <Input
                    {...control}
                    name={`step${index}_amount`}
                    inputMode="decimal"
                    dir="ltr"
                    aria-invalid={errors[`step${index}` as keyof TypeFormErrors] ? true : undefined}
                    value={step.amount}
                    onChange={(event) => setStep(index, { amount: event.target.value })}
                  />
                )}
              </Field>
            ) : null}
          </div>
        ))}
      </fieldset>
      <CheckboxField name="active" label={t('table.field.active')} checked={values.active} onChange={(checked) => set('active', checked)} />
      {type ? <p className="text-xs text-muted-foreground">{t('table.editNote')}</p> : null}
    </FormDialog>
  );
}
