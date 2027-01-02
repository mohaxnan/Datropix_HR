import { useId } from 'react';
import { currentLocale } from '@/app/i18n';
import { InlineMessage } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { usePick } from '@/modules/approvals/approvalsUi';
import { FormulaSentence } from '@/modules/payroll/formula/FormulaField';
import { withNamesApart } from '@/modules/payroll/formula/formulaModel';
import type { Settlement } from './eosTypes';
import { Money } from './eosUi';
import { useEosTranslation } from './useEosTranslation';

/**
 * What the formulas of his pay group gave, as the settlement was calculated (T-0290 S-B). The one of Art. 77 pays nothing once the amount of
 * his contract was typed: then it is not told.
 */
export function FormulasUsed({ settlement: s }: { settlement: Settlement }) {
  const { t, i18n } = useEosTranslation();
  const dates = useDateFormatters();
  const pick = usePick();
  const id = useId();
  const language = currentLocale(i18n) === 'en' ? 'en' : 'ar';
  const used = (s.formulas ?? []).filter(({ formula }) => formula !== 'ART_77' || !s.contract_compensation);
  if (used.length === 0) return null;
  return (
    <section aria-labelledby={id} className="flex flex-col gap-3 rounded-card border border-border bg-card p-4 print:hidden">
      <div>
        <h2 id={id} className="text-base font-semibold">
          {t('formulasUsed.title')}
        </h2>
        <p className="text-sm text-muted-foreground">{t('formulasUsed.hint')}</p>
      </div>
      <ul className="flex flex-col divide-y divide-border text-sm">
        {used.map((one) => (
          <li key={one.formula} className="flex flex-col gap-2 py-3">
            <p>
              <span className="font-medium">{t(`settings.formula.title.${one.formula}`)}</span> <span className="text-muted-foreground">({t('formulasUsed.since', { date: dates.civil(one.effective_from) })})</span>
            </p>
            <FormulaSentence text={withNamesApart(one.sentence[language], language)} />
            {one.amount === null ? (
              <InlineMessage tone="warning">
                {pick(one.problem_ar ?? '', one.problem_en ?? '')} {t('formulasUsed.stopped')}
              </InlineMessage>
            ) : (
              <p>
                {t('formulasUsed.gave')} <Money halalas={one.amount} unit />
              </p>
            )}
            <p>
              {t('formulasUsed.byRules')} <Money halalas={one.by_rules} unit />
            </p>
            {one.raised ? <InlineMessage tone="warning">{t('formulasUsed.raised')}</InlineMessage> : null}
          </li>
        ))}
      </ul>
    </section>
  );
}
