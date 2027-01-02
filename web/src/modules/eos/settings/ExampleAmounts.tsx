import { useState } from 'react';
import { Field, Input } from '@/components/ui/field';
import type { Vocabulary } from '@/modules/payroll/formula/formulaModel';
import { useFormulaNames } from '@/modules/payroll/formula/useFormulaNames';
import { parseSar, sarInputValue } from '@/modules/payroll/payrollModel';
import { useEosTranslation } from '../useEosTranslation';

/** Nothing typed is 0: he does not have the allowance. */
const halalasOf = (text: string) => (/^[\s0٠]*([.٫][0٠]*)?\s*$/.test(text) ? 0 : parseSar(text));

/** What each allowance of the formula is in the example, and which amount of it counts in a settlement. */
export function ExampleAmounts({ known, codes, amounts, onChange }: { known: Vocabulary; codes: readonly string[]; /** In halalas. */ amounts: Readonly<Record<string, number>>; onChange: (code: string, halalas: number) => void }) {
  const { t } = useEosTranslation();
  const names = useFormulaNames(known);
  const [typed, setTyped] = useState<Readonly<Record<string, string>>>({});
  return (
    <fieldset className="flex flex-col gap-2 text-sm" data-example-amounts="">
      <legend className="mb-1 font-medium">{t('settings.formula.amounts.title')}</legend>
      <p className="text-xs text-muted-foreground">{t('settings.formula.amounts.about')}</p>
      <div className="flex flex-wrap gap-3">
        {codes.map((code) => {
          const text = typed[code] ?? (amounts[code] ? sarInputValue(amounts[code]) : '');
          return (
            <Field key={code} label={t('settings.formula.amounts.of', { name: names.nameOf({ type: 'ITEM', code }) })} error={halalasOf(text) === null ? t('settings.formula.amounts.wrong') : null}>
              {(control) => (
                <Input
                  {...control}
                  dir="ltr"
                  inputMode="decimal"
                  autoComplete="off"
                  className="w-40 max-md:h-11"
                  placeholder="0.00"
                  value={text}
                  onChange={({ target }) => {
                    setTyped((before) => ({ ...before, [code]: target.value }));
                    // The example keeps the last amount that could be read, and says which.
                    const halalas = halalasOf(target.value);
                    if (halalas !== null) onChange(code, halalas);
                  }}
                />
              )}
            </Field>
          );
        })}
      </div>
    </fieldset>
  );
}
