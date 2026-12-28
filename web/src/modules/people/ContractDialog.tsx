import { intlLocaleTag } from '@datropix/i18n';
import { useId, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Riyal } from '@/components/common/Riyal';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import {
  type ContractErrors,
  type ContractField,
  type ContractValues,
  EMPLOYMENT_KINDS,
  type KindErrors,
  type KindValues,
  contractServerErrors,
  contractTotal,
  contractValues,
  emptyContractValues,
  emptyKindValues,
  eosFixed,
  kindServerErrors,
  kindValues,
  toContractInput,
  toKindInput,
  validateContract,
  validateKind,
  withKind,
} from './contractForm';
import { FormDialog } from './FormDialog';
import { peopleApi } from './peopleApi';
import type { Contract, EmploymentKind } from './peopleTypes';
import { useBilingual } from './peopleUi';
import { usePeopleTranslation } from './usePeopleTranslation';

/** Halalas → "8,000.00 ر.س." in the active language (Money is an integer number of halalas). */
export function useMoney() {
  const { locale } = useBilingual();
  const format = new Intl.NumberFormat(intlLocaleTag(locale), { style: 'currency', currency: 'SAR' });
  return (halalas: number) => format.format(halalas / 100);
}

/** The same amount shown on its own, with the riyal symbol. */
export function ContractMoney({ halalas }: { halalas: number }) {
  const { t } = useTranslation();
  const { locale } = useBilingual();
  const format = new Intl.NumberFormat(intlLocaleTag(locale), { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  return <Riyal amount={format.format(halalas / 100)} unit={t('money.sar')} />;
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
  const [values, setValues] = useState<ContractValues>(() =>
    contract ? contractValues(contract) : { ...emptyContractValues(defaultStart), ...(saudi ? {} : { contract_type: 'FIXED' }) },
  );
  const [kind, setKind] = useState<KindValues>(() => (contract ? kindValues(contract) : emptyKindValues()));
  const [errors, setErrors] = useState<ContractErrors>({});
  const [kindErrors, setKindErrors] = useState<KindErrors>({});
  const eosHint = useId();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  const set = (field: ContractField) => (event: { target: { value: string } }) => {
    const value = event.target.value;
    setValues((prev) => ({ ...prev, [field]: value }));
    if (errors[field]) setErrors((prev) => ({ ...prev, [field]: undefined }));
    if (field === 'contract_type' && kindErrors.contract_type) setKindErrors((prev) => ({ ...prev, contract_type: undefined }));
  };

  async function submit(): Promise<boolean> {
    setFailure(null);
    const found = validateContract(values);
    const kindFound = validateKind(kind, values.contract_type);
    setErrors(found);
    setKindErrors(kindFound);
    if (Object.keys(found).length > 0 || Object.keys(kindFound).length > 0) return true;
    setSaving(true);
    const body = { ...toContractInput(values), ...toKindInput(kind) };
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
    const kindFieldErrors = kindServerErrors(outcome.failure.details);
    setErrors(fieldErrors);
    setKindErrors(kindFieldErrors);
    setFailure(outcome.failure);
    return Object.keys(fieldErrors).length + Object.keys(kindFieldErrors).length > 0;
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
      hasErrors={Object.values(errors).some(Boolean) || Object.values(kindErrors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
    >
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <Field
          label={t('contractForm.field.contract_type')}
          required
          hint={saudi ? undefined : t('contractForm.hint.nonSaudi')}
          error={errors.contract_type || kindErrors.contract_type ? t((errors.contract_type ?? kindErrors.contract_type)!) : undefined}
        >
          {(control) => (
            <Select {...control} name="contract_type" value={values.contract_type} onChange={set('contract_type')}>
              {saudi || values.contract_type === 'INDEFINITE' ? <option value="INDEFINITE">{t('contractType.INDEFINITE')}</option> : null}
              <option value="FIXED">{t('contractType.FIXED')}</option>
            </Select>
          )}
        </Field>
        <Field
          label={t('contractForm.field.employment_kind')}
          hint={t('contractForm.hint.employmentKind')}
          error={kindErrors.employment_kind ? t(kindErrors.employment_kind) : undefined}
        >
          {(control) => (
            <Select
              {...control}
              name="employment_kind"
              value={kind.employment_kind}
              onChange={(event) => {
                setKind((prev) => withKind(prev, event.target.value as EmploymentKind));
                if (kindErrors.contract_type) setKindErrors((prev) => ({ ...prev, contract_type: undefined }));
              }}
            >
              {EMPLOYMENT_KINDS.map((one) => (
                <option key={one} value={one}>
                  {t(`employmentKind.${one}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        {field('weekly_hours', { required: true, hint: t('contractForm.hint.hours') })}
        <Field
          label={t('contractForm.field.work_days_per_week')}
          hint={t(kind.employment_kind === 'PART_TIME' ? 'contractForm.hint.workDaysPartTime' : 'contractForm.hint.workDays')}
          error={kindErrors.work_days_per_week ? t(kindErrors.work_days_per_week) : undefined}
        >
          {(control) => (
            <Input
              {...control}
              name="work_days_per_week"
              dir="ltr"
              inputMode="numeric"
              autoComplete="off"
              value={kind.work_days_per_week}
              onChange={(event) => {
                const value = event.target.value;
                setKind((prev) => ({ ...prev, work_days_per_week: value }));
                if (kindErrors.work_days_per_week) setKindErrors((prev) => ({ ...prev, work_days_per_week: undefined }));
              }}
            />
          )}
        </Field>
        {field('start_date', { required: true, type: 'date' })}
        {fixed ? field('end_date', { required: true, type: 'date' }) : null}
        {field('probation_end_date', { type: 'date', hint: t('contractForm.hint.probation') })}
      </div>
      <div className="flex flex-col gap-1">
        <label className="flex min-h-(--control-height) items-center gap-2 text-sm font-medium">
          <input
            type="checkbox"
            name="eos_applies"
            aria-describedby={`${eosHint} ${eosHint}-unused`}
            className="size-4 accent-primary"
            checked={kind.eos_applies}
            disabled={eosFixed(kind.employment_kind)}
            onChange={(event) => {
              const checked = event.target.checked;
              setKind((prev) => ({ ...prev, eos_applies: checked, eosChosen: true }));
            }}
          />
          {t('contractForm.field.eos_applies')}
        </label>
        <p id={eosHint} className="text-xs text-muted-foreground">{t(eosHintKey(kind))}</p>
        <p id={`${eosHint}-unused`} className="text-xs text-muted-foreground">
          {t('profile.contract.eosNotUsed')}
        </p>
        {kindErrors.eos_applies ? <p className="text-xs font-medium text-danger-fg">{t(kindErrors.eos_applies)}</p> : null}
      </div>
      <fieldset className="flex flex-col gap-4">
        <legend className="mb-1 text-sm font-medium">{t('contractForm.salary')}</legend>
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
          {field('basic_salary', { required: true, money: true })}
          {field('housing_allowance', { required: true, money: true })}
          {field('other_allowances', { required: true, money: true })}
        </div>
        <p className="text-sm" aria-live="polite">
          {t('contractForm.total')}: <strong>{total === null ? '—' : <ContractMoney halalas={total} />}</strong>
        </p>
      </fieldset>
    </FormDialog>
  );
}

/** Full time: the box is fixed and says why (Labor Law Arts. 84 and 8); part time: ticked only if the contract grants it. */
function eosHintKey(kind: { employment_kind: EmploymentKind }): string {
  return eosFixed(kind.employment_kind) ? 'contractForm.hint.eosFullTime' : 'contractForm.hint.eosPartTime';
}
