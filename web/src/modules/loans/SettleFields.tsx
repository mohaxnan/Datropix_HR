import { Field, Input } from '@/components/ui/field';
import { Choice } from './ChangeFields';
import type { SettleValues } from './loansModel';
import type { SettleEffect } from './loanTypes';
import { useLoansTranslation } from './useLoansTranslation';

const EFFECTS: readonly SettleEffect[] = ['FEWER_INSTALLMENTS', 'SMALLER_INSTALLMENTS'];

/** How much is paid early: everything outside payroll runs, or a part and what the part changes. */
export function SettleFields({
  values,
  error,
  onChange,
}: {
  values: SettleValues;
  error?: string;
  onChange: (change: Partial<SettleValues>) => void;
}) {
  const { t } = useLoansTranslation();
  return (
    <>
      <Choice
        label={t('settle.howMuch')}
        name="settle_part"
        options={(['all', 'part'] as const).map((key) => ({ key, label: t(`settle.part.${key}`) }))}
        value={values.part}
        onChange={(part) => onChange({ part })}
      />
      {values.part === 'part' ? (
        <>
          <Field label={t('settle.amount')} required error={error ? t(error) : undefined}>
            {(control) => (
              <Input {...control} name="amount" inputMode="decimal" dir="ltr" value={values.amount} onChange={(event) => onChange({ amount: event.target.value })} />
            )}
          </Field>
          <Choice
            label={t('settle.effectLabel')}
            name="settle_effect"
            options={EFFECTS.map((key) => ({ key, label: t(`settle.effect.${key}`) }))}
            value={values.effect}
            onChange={(effect) => onChange({ effect })}
          />
        </>
      ) : null}
    </>
  );
}
