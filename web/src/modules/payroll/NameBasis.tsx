import { Field, Input, Select } from '@/components/ui/field';
import type { CompanyEntryName, CompanyEntryNamePatch, DeductionBasis } from './payrollTypes';
import { usePayrollTranslation } from './usePayrollTranslation';

// What allows a deduction, as HR records it on the name (T-0170, D19). A record only: it changes no amount and
// no run, and nothing asks for it.

export const BASES: readonly DeductionBasis[] = [
  'WRITTEN_CONSENT',
  'EMPLOYER_LOAN',
  'STATUTORY',
  'SAVINGS_FUND',
  'HOUSING_SCHEME',
  'VIOLATION_OR_DAMAGE',
  'COURT_ORDER',
];
/** Contract `CompanyEntryNamePatch.legal_basis_note`. */
export const MAX_BASIS_NOTE = 500;

export interface BasisValues {
  basis: DeductionBasis | '';
  note: string;
}

export const basisOf = (name: CompanyEntryName): BasisValues => ({ basis: name.legal_basis ?? '', note: name.legal_basis_note ?? '' });

/** Only what changed. Taking the basis away takes its note with it; an empty note removes the note alone. */
export function basisPatch(name: CompanyEntryName, { basis, note }: BasisValues): CompanyEntryNamePatch {
  const before = basisOf(name);
  if (!basis) return before.basis ? { legal_basis: null } : {};
  return {
    ...(basis !== before.basis ? { legal_basis: basis } : {}),
    ...(note.trim() !== before.note ? { legal_basis_note: note.trim() } : {}),
  };
}

/** The choice with one plain sentence about what it means, and HR's own words to it. */
export function BasisFields({
  values,
  error,
  onChange,
  required = false,
  basisError,
}: {
  values: BasisValues;
  /** What is wrong with the note. */
  error?: string;
  onChange: (next: BasisValues) => void;
  /** The server asks for a basis here (`/v1/payroll/pay-items`), or does not let it be taken away. */
  required?: boolean;
  basisError?: string;
}) {
  const { t } = usePayrollTranslation();
  const { basis, note } = values;
  return (
    <>
      <Field label={t(required ? 'basis.labelRequired' : 'basis.label')} hint={basis ? t(`basis.means.${basis}`) : t(required ? 'basis.hintRequired' : 'basis.hint')} required={required} error={basisError}>
        {(control) => (
          <Select {...control} name="legal_basis" value={basis} onChange={({ target }) => onChange({ ...values, basis: target.value as BasisValues['basis'] })}>
            <option value="">{t(required ? 'basis.choose' : 'basis.none')}</option>
            {BASES.map((one) => (
              <option key={one} value={one}>
                {t(`basis.name.${one}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {basis ? (
        <Field label={t('basis.note')} hint={t('basis.noteHint')} error={error}>
          {(control) => <Input {...control} value={note} onChange={({ target }) => onChange({ ...values, note: target.value })} />}
        </Field>
      ) : null}
    </>
  );
}
