import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { EmployeeSelect, useEmployeeDirectory } from '@/modules/time/timeUi';
import { FormDialog } from './FormDialog';
import {
  type OrgHeadErrors,
  type OrgHeadValues,
  type OrgUnitErrors,
  type OrgUnitValues,
  type PositionErrors,
  type PositionValues,
  TITLE_MAX,
  allowedParents,
  chooseHead,
  orgHeadChanged,
  orgHeadServerErrors,
  orgHeadValues,
  orgServerErrors,
  orgUnitChanged,
  orgUnitValues,
  positionValues,
  toOrgHeadInput,
  toOrgUnitInput,
  toPositionInput,
  validateOrgHead,
  validateOrgUnit,
  validatePosition,
} from './orgForms';
import { peopleApi } from './peopleApi';
import type { OrgUnit, Position } from './peopleTypes';
import { useBilingual } from './peopleUi';
import { usePeopleTranslation } from './usePeopleTranslation';

const UNIT_FIELDS = ['name_ar', 'name_en', 'code', 'parent_id'] as const;
const POSITION_FIELDS = ['title_ar', 'title_en', 'ssco_code'] as const;

/**
 * Add or edit a department (`unit` null = add, under `parentId` when given), with its head (T-0171). The
 * unit and the head are two calls: when only the head is refused, the unit stays saved, the dialog says so
 * and the next Save sends the head alone.
 */
export function OrgUnitDialog({
  unit,
  parentId,
  units,
  onClose,
  onSaved,
}: {
  unit: OrgUnit | null;
  parentId?: string;
  units: readonly OrgUnit[];
  /** `changed`: the unit was saved before the dialog was closed (its head was not). */
  onClose: (changed: boolean) => void;
  onSaved: (saved: OrgUnit) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const today = useTodayCivilDate();
  const directory = useEmployeeDirectory({ activeOnly: true });
  // The unit as the server has it: the saved one once the first call succeeded.
  const [stored, setStored] = useState<OrgUnit | null>(unit);
  const [values, setValues] = useState<OrgUnitValues>(() => orgUnitValues(unit, parentId));
  const [errors, setErrors] = useState<OrgUnitErrors>({});
  const [head, setHead] = useState<OrgHeadValues>(() => orgHeadValues(unit));
  const [headErrors, setHeadErrors] = useState<OrgHeadErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  const set = (field: keyof OrgUnitValues) => (event: { target: { value: string } }) => {
    const value = event.target.value;
    setValues((prev) => ({ ...prev, [field]: value }));
    if (errors[field]) setErrors((prev) => ({ ...prev, [field]: undefined }));
  };

  async function submit(): Promise<boolean> {
    setFailure(null);
    const found = validateOrgUnit(values);
    const headFound = validateOrgHead(head, today);
    setErrors(found);
    setHeadErrors(headFound);
    if (Object.keys(found).length + Object.keys(headFound).length > 0) return true;
    setSaving(true);
    const outcome = await save();
    setSaving(false);
    return outcome;
  }

  /** Saves what changed: the unit, then its head. Returns true when a field was refused. */
  async function save(): Promise<boolean> {
    let current = stored;
    if (!current || orgUnitChanged(current, values)) {
      const id = current?.id;
      const body = toOrgUnitInput(values);
      const outcome = await callApi(() => (id ? peopleApi.updateOrgUnit(client, id, body) : peopleApi.createOrgUnit(client, body)));
      if (!outcome.ok) {
        const fieldErrors = orgServerErrors(outcome.failure.details, UNIT_FIELDS);
        setErrors(fieldErrors);
        setFailure(outcome.failure);
        return Object.keys(fieldErrors).length > 0;
      }
      current = outcome.data;
      setStored(current);
    }
    if (orgHeadChanged(current, head)) {
      const { id } = current;
      const outcome = await callApi(() => peopleApi.setOrgUnitHead(client, id, toOrgHeadInput(head)));
      if (!outcome.ok) {
        const fieldErrors = orgHeadServerErrors(outcome.failure.details);
        setHeadErrors(fieldErrors);
        setFailure(outcome.failure);
        return Object.keys(fieldErrors).length > 0;
      }
      current = outcome.data;
    }
    onSaved(current);
    return false;
  }

  function setHeadField(next: OrgHeadValues) {
    setHead(next);
    setHeadErrors({});
  }

  const error = (field: keyof OrgUnitValues) => (errors[field] ? t(errors[field]!) : undefined);
  const parents = allowedParents(units, stored?.id ?? null);
  const unitSaved = stored !== unit;
  // The recorded head stays in the list when he left, or when the directory does not reach him.
  const recorded = stored?.head ?? null;
  const people =
    recorded && !directory.byId.has(recorded.employee.id) ? [recorded.employee, ...directory.list] : directory.list;
  const headIssue = recorded?.issue && head.employee_id === recorded.employee.id ? recorded.issue : null;
  return (
    <FormDialog
      title={unit ? t('orgForm.unitTitleEdit', { name: pick(unit.name_ar, unit.name_en) }) : t('orgForm.unitTitleNew')}
      description={t('orgForm.unitDescription')}
      saving={saving}
      failure={failure}
      hasErrors={[...Object.values(errors), ...Object.values(headErrors)].some(Boolean)}
      onClose={() => onClose(unitSaved)}
      onSubmit={submit}
    >
      {unitSaved ? <InlineMessage tone="info">{t('orgForm.head.unitSavedOnly')}</InlineMessage> : null}
      <Field label={t('orgForm.field.name_ar')} required error={error('name_ar')}>
        {(control) => (
          <Input {...control} name="name_ar" lang="ar" dir="rtl" maxLength={TITLE_MAX} value={values.name_ar} onChange={set('name_ar')} />
        )}
      </Field>
      <Field label={t('orgForm.field.name_en')} required error={error('name_en')}>
        {(control) => (
          <Input {...control} name="name_en" lang="en" dir="ltr" maxLength={TITLE_MAX} value={values.name_en} onChange={set('name_en')} />
        )}
      </Field>
      <Field label={t('orgForm.field.code')} hint={t('orgForm.hint.code')} error={error('code')}>
        {(control) => <Input {...control} name="code" dir="ltr" autoComplete="off" value={values.code} onChange={set('code')} />}
      </Field>
      <Field label={t('orgForm.field.parent_id')} hint={t('orgForm.hint.parent')} error={error('parent_id')}>
        {(control) => (
          <Select {...control} name="parent_id" value={values.parent_id} onChange={set('parent_id')}>
            <option value="">{t('orgForm.topLevel')}</option>
            {parents.map((option) => (
              <option key={option.id} value={option.id}>
                {pick(option.name_ar, option.name_en)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      <Field
        label={t('orgForm.field.head')}
        hint={t('orgForm.hint.head')}
        error={headErrors.employee_id ? t(headErrors.employee_id) : undefined}
      >
        {(control) => (
          <EmployeeSelect
            control={control}
            name="head_employee_id"
            employees={people}
            value={head.employee_id}
            onChange={(id) => setHeadField(chooseHead(stored, id, today))}
            placeholder={t('orgForm.head.none')}
          />
        )}
      </Field>
      {directory.people.state.status === 'loading' ? (
        <p role="status" className="text-xs text-muted-foreground">
          {t('orgForm.head.loading')}
        </p>
      ) : directory.people.state.status === 'failed' ? (
        <InlineMessage tone="warning">
          {t('orgForm.head.listFailed')}{' '}
          <Button type="button" size="sm" variant="outline" onClick={directory.people.reload}>
            {t('orgForm.head.retry')}
          </Button>
        </InlineMessage>
      ) : directory.truncated ? (
        <p className="text-xs text-muted-foreground">{t('orgForm.head.truncated', { n: directory.list.length })}</p>
      ) : null}
      {headIssue ? <InlineMessage tone="warning">{t(`org.headIssueHelp.${headIssue}`)}</InlineMessage> : null}
      {head.employee_id ? (
        <Field
          label={t('orgForm.field.head_since')}
          hint={t('orgForm.hint.head_since')}
          required
          error={headErrors.since ? t(headErrors.since) : undefined}
        >
          {(control) => (
            <Input
              {...control}
              type="date"
              name="head_since"
              max={today}
              value={head.since}
              onChange={(event) => setHeadField({ ...head, since: event.target.value })}
            />
          )}
        </Field>
      ) : null}
    </FormDialog>
  );
}

/** Add or edit a position (`position` null = add). */
export function PositionDialog({
  position,
  onClose,
  onSaved,
}: {
  position: Position | null;
  onClose: () => void;
  onSaved: (saved: Position) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const [values, setValues] = useState<PositionValues>(() => positionValues(position));
  const [errors, setErrors] = useState<PositionErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  const set = (field: keyof PositionValues) => (event: { target: { value: string } }) => {
    const value = event.target.value;
    setValues((prev) => ({ ...prev, [field]: value }));
    if (errors[field]) setErrors((prev) => ({ ...prev, [field]: undefined }));
  };

  async function submit(): Promise<boolean> {
    setFailure(null);
    const found = validatePosition(values);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const body = toPositionInput(values);
    const outcome = await callApi(() =>
      position ? peopleApi.updatePosition(client, position.id, body) : peopleApi.createPosition(client, body),
    );
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const fieldErrors = orgServerErrors(outcome.failure.details, POSITION_FIELDS);
    setErrors(fieldErrors);
    setFailure(outcome.failure);
    return Object.keys(fieldErrors).length > 0;
  }

  const error = (field: keyof PositionValues) => (errors[field] ? t(errors[field]!) : undefined);
  return (
    <FormDialog
      title={
        position ? t('orgForm.positionTitleEdit', { name: pick(position.title_ar, position.title_en) }) : t('orgForm.positionTitleNew')
      }
      description={t('orgForm.positionDescription')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
    >
      <Field label={t('orgForm.field.title_ar')} required error={error('title_ar')}>
        {(control) => (
          <Input {...control} name="title_ar" lang="ar" dir="rtl" maxLength={TITLE_MAX} value={values.title_ar} onChange={set('title_ar')} />
        )}
      </Field>
      <Field label={t('orgForm.field.title_en')} required error={error('title_en')}>
        {(control) => (
          <Input {...control} name="title_en" lang="en" dir="ltr" maxLength={TITLE_MAX} value={values.title_en} onChange={set('title_en')} />
        )}
      </Field>
      <Field label={t('orgForm.field.ssco_code')} hint={t('orgForm.hint.ssco')} error={error('ssco_code')}>
        {(control) => (
          <Input {...control} name="ssco_code" dir="ltr" inputMode="numeric" autoComplete="off" value={values.ssco_code} onChange={set('ssco_code')} />
        )}
      </Field>
    </FormDialog>
  );
}
