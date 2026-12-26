import type { ReactNode } from 'react';
import { Field, Input, Select } from '@/components/ui/field';
import { type CatalogueKind, offeredValues } from './catalogues/cataloguesModel';
import { useCatalogues } from './catalogues/useCatalogues';
import type { ContractField } from './contractForm';
import type { FormField } from './employeeForm';
import { ManagerSelect } from './ManagerSelect';
import { NationalitySelect } from './NationalitySelect';
import { useBilingual } from './peopleUi';
import type { usePeopleLookups } from './usePeopleLookups';
import { usePeopleTranslation } from './usePeopleTranslation';

/** The fields of a new employee, shared by the form in one go and by the steps (T-0210). */

export type PersonField = FormField | `contract.${ContractField}`;

/** Codes, numbers and dates are Latin-script values: typed and shown left-to-right. */
const LTR_FIELDS: ReadonlySet<PersonField> = new Set<PersonField>([
  'employee_code',
  'first_name_en',
  'second_name_en',
  'third_name_en',
  'family_name_en',
  'mobile',
  'id_number',
  'passport_number',
  'iban',
]);

export interface PersonForm {
  value: (field: PersonField) => string;
  /** i18n key of the problem. */
  error: (field: PersonField) => string | undefined;
  set: (field: PersonField, value: string) => void;
}

/** The label of a field, also where a problem in it is named. */
export function fieldLabelKey(field: PersonField): string {
  return field.startsWith('contract.') ? `contractForm.field.${field.slice('contract.'.length)}` : `form.field.${field}`;
}

interface TextOptions {
  required?: boolean;
  type?: string;
  hint?: ReactNode;
  inputMode?: 'decimal' | 'numeric';
}

export function TextField({ form, field, required = false, type = 'text', hint, inputMode }: { form: PersonForm; field: PersonField } & TextOptions) {
  const { t } = usePeopleTranslation();
  const error = form.error(field);
  return (
    <Field label={t(fieldLabelKey(field))} required={required} hint={hint} error={error ? t(error) : undefined}>
      {(control) => (
        <Input
          {...control}
          name={field}
          type={type}
          inputMode={inputMode}
          dir={LTR_FIELDS.has(field) || field.startsWith('contract.') ? 'ltr' : undefined}
          autoComplete="off"
          value={form.value(field)}
          onChange={(event) => form.set(field, event.target.value)}
        />
      )}
    </Field>
  );
}

export function SelectField({
  form,
  field,
  options,
  required = false,
}: {
  form: PersonForm;
  field: PersonField;
  options: ReadonlyArray<{ value: string; label: string }>;
  required?: boolean;
}) {
  const { t } = usePeopleTranslation();
  const error = form.error(field);
  return (
    <Field label={t(fieldLabelKey(field))} required={required} error={error ? t(error) : undefined}>
      {(control) => (
        <Select {...control} name={field} value={form.value(field)} onChange={(event) => form.set(field, event.target.value)}>
          <option value="">{t(required ? 'form.choose' : 'form.none')}</option>
          {options.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
        </Select>
      )}
    </Field>
  );
}

export function NameFields({ form }: { form: PersonForm }) {
  return (
    <>
      <TextField form={form} field="first_name_ar" required />
      <TextField form={form} field="second_name_ar" />
      <TextField form={form} field="third_name_ar" />
      <TextField form={form} field="family_name_ar" required />
      <TextField form={form} field="first_name_en" required />
      <TextField form={form} field="second_name_en" />
      <TextField form={form} field="third_name_en" />
      <TextField form={form} field="family_name_en" required />
    </>
  );
}

export function PersonalFields({ form }: { form: PersonForm }) {
  const { t } = usePeopleTranslation();
  const error = form.error('nationality');
  return (
    <>
      <SelectField
        form={form}
        field="gender"
        required
        options={[
          { value: 'MALE', label: t('gender.MALE') },
          { value: 'FEMALE', label: t('gender.FEMALE') },
        ]}
      />
      <TextField form={form} field="birth_date" type="date" />
      <Field label={t('form.field.nationality')} required error={error ? t(error) : undefined}>
        {(control) => (
          <NationalitySelect
            {...control}
            name="nationality"
            value={form.value('nationality')}
            onChange={(event) => form.set('nationality', event.target.value)}
          />
        )}
      </Field>
      <TextField form={form} field="mobile" type="tel" hint={t('form.hint.mobile')} />
    </>
  );
}

export function IdentityFields({ form }: { form: PersonForm }) {
  const { t } = usePeopleTranslation();
  return (
    <>
      <SelectField
        form={form}
        field="id_type"
        required
        options={[
          { value: 'NATIONAL_ID', label: t('idType.NATIONAL_ID') },
          { value: 'IQAMA', label: t('idType.IQAMA') },
        ]}
      />
      <TextField form={form} field="id_number" required hint={t('form.hint.id_number')} />
      <TextField form={form} field="passport_number" />
      <TextField form={form} field="iban" hint={t('form.hint.iban')} />
    </>
  );
}

/** Number, first day and company; `place` adds where he works in it (only for a new employee, T-0200). */
export function JobFields({
  form,
  lookups,
  place,
}: {
  form: PersonForm;
  lookups: ReturnType<typeof usePeopleLookups>;
  place: boolean;
}) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  return (
    <>
      <TextField form={form} field="employee_code" required />
      <TextField form={form} field="hire_date" required type="date" />
      <SelectField
        form={form}
        field="legal_entity_id"
        required
        options={lookups.entities.map((e) => ({ value: e.id, label: pick(e.name_ar, e.name_en) }))}
      />
      {place ? (
        <>
          <SelectField form={form} field="org_unit_id" options={lookups.units.map((u) => ({ value: u.id, label: pick(u.name_ar, u.name_en) }))} />
          <SelectField form={form} field="position_id" options={lookups.positions.map((p) => ({ value: p.id, label: pick(p.title_ar, p.title_en) }))} />
          <ManagerSelect
            label={t('form.field.manager_id')}
            emptyLabel={t('form.none')}
            name="manager_id"
            value={form.value('manager_id')}
            error={form.error('manager_id') ? t(form.error('manager_id')!) : undefined}
            onChange={(id) => form.set('manager_id', id)}
          />
          <CatalogueSelect form={form} kind="BUSINESS_UNIT" field="business_unit_id" />
          <CatalogueSelect form={form} kind="GRADE" field="grade_id" />
        </>
      ) : null}
    </>
  );
}

/**
 * A business unit or a grade for a new employee (T-0249 S1): only switched-on values are offered. One kept on a
 * draft and switched off since stays listed, marked, so the person sees why finishing refuses it.
 */
function CatalogueSelect({ form, kind, field }: { form: PersonForm; kind: CatalogueKind; field: 'business_unit_id' | 'grade_id' }) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const catalogues = useCatalogues();
  const chosen = form.value(field);
  const offered = offeredValues(catalogues.listOf(kind), chosen);
  // A company without this catalogue is not asked; a value that cannot be named any more still shows.
  if (offered.length === 0 && !chosen) return null;
  return (
    <SelectField
      form={form}
      field={field}
      options={offered.map((value) => {
        const name = pick(value.name_ar, value.name_en);
        return { value: value.id, label: value.active ? name : t('catalogue.offOption', { name }) };
      })}
    />
  );
}

export function FormSection({ title, children }: { title: string; children: ReactNode }) {
  return (
    <fieldset className="flex flex-col gap-4 rounded-card border border-border p-4">
      <legend className="px-1 text-base font-semibold">{title}</legend>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">{children}</div>
    </fieldset>
  );
}
