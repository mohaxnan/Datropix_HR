import { intlLocaleTag } from '@datropix/i18n';
import { useState } from 'react';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import {
  type ContractErrors,
  type ContractField,
  type ContractValues,
  contractServerErrors,
  contractTotal,
  contractValues,
  emptyContractValues,
  toContractInput,
  validateContract,
} from './contractForm';
import { FormDialog } from './FormDialog';
import { peopleApi } from './peopleApi';
import type { Contract } from './peopleTypes';
import { useBilingual } from './peopleUi';
import { usePeopleTranslation } from './usePeopleTranslation';

/** Halalas → "8,000.00 ر.س." in the active language (Money is an integer number of halalas). */
export function useMoney() {
  const { locale } = useBilingual();
  const format = new Intl.NumberFormat(intlLocaleTag(locale), { style: 'currency', currency: 'SAR' });
  return (halalas: number) => format.format(halalas / 100);
}

/** Add or edit one contract of an employee (`contract` null = add, starting on `defaultStart`). */
export function ContractDialog({
  employeeId,
  contract,
  defaultStart,
  saudi = true,
  onClose,
  onSaved,
}: {
  employeeId: string;
  contract: Contract | null;
  defaultStart: string;
  /** A non-Saudi's contract is always fixed term (Art. 37, R-CT-05): the open-ended choice is not offered. */
  saudi?: boolean;
  onClose: () => void;
  onSaved: (saved: Contract) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const money = useMoney();
  const [values, setValues] = useState<ContractValues>(() =>
    contract ? contractValues(contract) : { ...emptyContractValues(defaultStart), ...(saudi ? {} : { contract_type: 'FIXED' }) },
  );
  const [errors, setErrors] = useState<ContractErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  const set = (field: ContractField) => (event: { target: { value: string } }) => {
    const value = event.target.value;
    setValues((prev) => ({ ...prev, [field]: value }));
    if (errors[field]) setErrors((prev) => ({ ...prev, [field]: undefined }));
  };

  async function submit(): Promise<boolean> {
    setFailure(null);
    const found = validateContract(values);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const body = toContractInput(values);
    const outcome = await callApi(() =>
      contract
        ? peopleApi.updateContract(client, employeeId, contract.id, body)
        : peopleApi.createContract(client, employeeId, body),
    );
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const fieldErrors = contractServerErrors(outcome.failure.details);
    setErrors(fieldErrors);
    setFailure(outcome.failure);
    return Object.keys(fieldErrors).length > 0;
  }

  const field = (
    name: ContractField,
    { required = false, type = 'text', hint, money: isMoney = false }: { required?: boolean; type?: string; hint?: string; money?: boolean } = {},
  ) => (
    <Field
      label={t(`contractForm.field.${name}`)}
      required={required}
      hint={hint}
      error={errors[name] ? t(errors[name]!) : undefined}
    >
      {(control) => (
        <Input
          {...control}
          name={name}
          type={type}
          dir="ltr"
          inputMode={isMoney ? 'decimal' : type === 'number' ? 'numeric' : undefined}
          autoComplete="off"
          value={values[name]}
          onChange={set(name)}
        />
      )}
    </Field>
  );

  const total = contractTotal(values);
  const fixed = values.contract_type === 'FIXED';
  return (
    <FormDialog
      title={contract ? t('contractForm.titleEdit') : t('contractForm.titleNew')}
      description={t('contractForm.description')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
    >
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <Field
          label={t('contractForm.field.contract_type')}
          required
          hint={saudi ? undefined : t('contractForm.hint.nonSaudi')}
          error={errors.contract_type ? t(errors.contract_type) : undefined}
        >
          {(control) => (
            <Select {...control} name="contract_type" value={values.contract_type} onChange={set('contract_type')}>
              {saudi || values.contract_type === 'INDEFINITE' ? <option value="INDEFINITE">{t('contractType.INDEFINITE')}</option> : null}
              <option value="FIXED">{t('contractType.FIXED')}</option>
            </Select>
          )}
        </Field>
        {field('weekly_hours', { required: true, hint: t('contractForm.hint.hours') })}
        {field('start_date', { required: true, type: 'date' })}
        {fixed ? field('end_date', { required: true, type: 'date' }) : null}
        {field('probation_end_date', { type: 'date', hint: t('contractForm.hint.probation') })}
      </div>
      <fieldset className="flex flex-col gap-4">
        <legend className="mb-1 text-sm font-medium">{t('contractForm.salary')}</legend>
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
          {field('basic_salary', { required: true, money: true })}
          {field('housing_allowance', { required: true, money: true })}
          {field('other_allowances', { required: true, money: true })}
        </div>
        <p className="text-sm" aria-live="polite">
          {t('contractForm.total')}: <strong>{total === null ? '—' : money(total)}</strong>
        </p>
      </fieldset>
    </FormDialog>
  );
}
