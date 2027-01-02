import { type ReactNode, useState } from 'react';
import { InlineMessage, Select } from '@/components/ui/field';
import { formatSar } from '../payrollModel';
import { RiyalText } from '../RiyalText';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { Choice } from './Choice';
import { type CalculationSettings, EXAMPLE_WAGE, dayExample, fixedDays, offeredOf } from './calcSettingsModel';
import { useValueText } from './calcSettingsUi';

// What the monthly salary is divided by (T-0286): the days of the calendar, or a fixed number of days chosen inside its card. The way
// "by parts" is a choice of the part month, in PartMonthChoice.tsx.

/** `picked`: the basis chosen now, null = as the company (`companyBasis`, null = not known). `lead`: the choice before the others. */
export function DayBasisChoice({ settings, picked, companyBasis, lead, onPick }: { settings: CalculationSettings; picked: string | null; companyBasis: string | null; lead?: ReactNode; onPick: (basis: string) => void }) {
  const { t } = usePayrollTranslation();
  const text = useValueText();
  const offered = offeredOf(settings, 'day_basis');
  const fixed = offered.filter((basis) => fixedDays(basis) !== null);
  const isFixed = picked !== null && fixed.includes(picked);
  const [lastFixed, setLastFixed] = useState(() => (isFixed ? picked : (fixed.find((basis) => basis === 'DAYS_30') ?? fixed[0] ?? '')));
  const shownFixed = isFixed ? picked : lastFixed;
  const basis = picked ?? companyBasis;
  return (
    <>
      {lead}
      {offered
        .filter((one) => !fixed.includes(one))
        .map((one) => (
          <Choice key={one} name="day_basis" checked={picked === one} label={text.label('day_basis', one)} about={text.about('day_basis', one)} onChange={() => onPick(one)} />
        ))}
      {shownFixed ? (
        <Choice name="day_basis" checked={isFixed} label={text.label('day_basis', shownFixed)} about={text.about('day_basis', shownFixed)} onChange={() => onPick(shownFixed)}>
          {isFixed && fixed.length > 1 ? (
            <Select
              name="fixed_days"
              aria-label={t('calc.day_basis.days')}
              className="mt-2.5 w-auto min-w-32"
              value={shownFixed}
              onChange={({ target }) => {
                setLastFixed(target.value);
                onPick(target.value);
              }}
            >
              {fixed.map((one) => (
                <option key={one} value={one}>
                  {t('calc.day_basis.fixed', { n: fixedDays(one)! })}
                </option>
              ))}
            </Select>
          ) : null}
        </Choice>
      ) : null}
      {basis ? <DayCost settings={settings} basis={basis} /> : null}
    </>
  );
}

/** What one day costs and gives with this basis, before it is saved. */
export function DayCost({ settings, basis }: { settings: CalculationSettings; basis: string }) {
  const { t } = usePayrollTranslation();
  const example = dayExample(settings, basis);
  if (!example) return null;
  const { rows, above, dearer, cheaper } = example;
  const someMonths = above?.months ?? null;
  return (
    <div data-day-cost={basis} role="group" aria-label={t('calc.cost.title')} className="flex flex-col gap-3 text-sm">
      <table className="w-full border-separate border-spacing-0 rounded-input bg-muted text-start">
        <caption className="pb-2 text-start font-semibold">
          <RiyalText>{t('calc.cost.caption', { amount: formatSar(EXAMPLE_WAGE) })}</RiyalText>
        </caption>
        <thead className="text-muted-foreground">
          <tr>
            {(['month', 'takenOff', 'added'] as const).map((column) => (
              <th key={column} scope="col" className="px-3.5 pt-2.5 pb-1 text-start font-normal">
                {t(`calc.cost.${column}`)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map(({ days, takenOff, added }) => (
            <tr key={days ?? 'every'}>
              <th scope="row" className="px-3.5 py-1.5 text-start font-normal">
                {days === null ? t('calc.cost.every') : t('calc.day_basis.fixed', { n: days })}
              </th>
              <td className="px-3.5 py-1.5">{formatSar(takenOff)}</td>
              <td className="px-3.5 py-1.5">{formatSar(added)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <div role="status" className="flex flex-col gap-2 empty:hidden">
        {above ? (
          <InlineMessage tone="warning">
            <RiyalText>
              {t(someMonths ? 'calc.cost.aboveSome' : 'calc.cost.aboveEvery', {
                months: someMonths?.join(t('common.comma')),
                days: above.days,
                divisor: above.divisor,
                high: formatSar(above.high),
                low: formatSar(above.low),
              })}
            </RiyalText>
          </InlineMessage>
        ) : null}
        {dearer ? <p className="text-muted-foreground">{t(someMonths ? 'calc.cost.dearerSome' : 'calc.cost.dearer')}</p> : null}
        {cheaper ? <p className="text-muted-foreground">{t('calc.cost.cheaper')}</p> : null}
      </div>
    </div>
  );
}
