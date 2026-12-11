import { useState } from 'react';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { FormDialog } from './FormDialog';
import {
  type OrgUnitErrors,
  type OrgUnitValues,
  type PositionErrors,
  type PositionValues,
  TITLE_MAX,
  allowedParents,
  orgServerErrors,
  orgUnitValues,
  positionValues,
  toOrgUnitInput,
  toPositionInput,
  validateOrgUnit,
  validatePosition,
} from './orgForms';
import { peopleApi } from './peopleApi';
import type { OrgUnit, Position } from './peopleTypes';
import { useBilingual } from './peopleUi';
import { usePeopleTranslation } from './usePeopleTranslation';

const UNIT_FIELDS = ['name_ar', 'name_en', 'code', 'parent_id'] as const;
const POSITION_FIELDS = ['title_ar', 'title_en', 'ssco_code'] as const;

/** Add or edit a department (`unit` null = add, under `parentId` when given). */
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
  onClose: () => void;
  onSaved: (saved: OrgUnit) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const [values, setValues] = useState<OrgUnitValues>(() => orgUnitValues(unit, parentId));
  const [errors, setErrors] = useState<OrgUnitErrors>({});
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
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const body = toOrgUnitInput(values);
    const outcome = await callApi(() =>
      unit ? peopleApi.updateOrgUnit(client, unit.id, body) : peopleApi.createOrgUnit(client, body),
    );
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const fieldErrors = orgServerErrors(outcome.failure.details, UNIT_FIELDS);
    setErrors(fieldErrors);
    setFailure(outcome.failure);
    return Object.keys(fieldErrors).length > 0;
  }

  const error = (field: keyof OrgUnitValues) => (errors[field] ? t(errors[field]!) : undefined);
  const parents = allowedParents(units, unit?.id ?? null);
  return (
    <FormDialog
      title={unit ? t('orgForm.unitTitleEdit', { name: pick(unit.name_ar, unit.name_en) }) : t('orgForm.unitTitleNew')}
      description={t('orgForm.unitDescription')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
    >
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
