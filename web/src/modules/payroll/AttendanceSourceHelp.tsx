import { useId } from 'react';
import { RiyalText } from './RiyalText';
import { usePayrollTranslation } from './usePayrollTranslation';

const CHOICES = ['CONFIRMED_SHEET', 'LIVE', 'NONE'] as const;
/** The figures of card T-0149 part 3, which the server has as a test. Fixed: nothing is calculated here. */
const PAID = { CONFIRMED_SHEET: '6,070.83', LIVE: '5,800.00', NONE: '6,000.00' } as const;
const UPGRADE = [
  ['was', '5,845.83'],
  ['doubled', '6,141.67'],
  ['now', '6,070.83'],
  ['live', '5,870.83'],
] as const;
const STEPS = ['confirm', 'entries', 'excused', 'minutes', 'sent', 'keep'] as const;

/**
 * What the three choices of `payroll.attendance_source` do to the same salary, and what to do before the first
 * run for a company that already runs payroll here. Shown on the setting, the run page and the month page.
 */
export function AttendanceSourceHelp({ upgradeOpen = false }: { upgradeOpen?: boolean }) {
  const { t } = usePayrollTranslation();
  const id = useId();
  return (
    <div className="flex max-w-3xl flex-col gap-3 text-sm">
      <dl className="flex flex-col gap-2">
        {CHOICES.map((choice) => (
          <div key={choice}>
            <dt className="font-semibold">{t(`source.name.${choice}`)}</dt>
            <dd className="text-muted-foreground">{t(`source.meaning.${choice}`)}</dd>
          </div>
        ))}
      </dl>
      <p id={id} className="text-muted-foreground">
        <RiyalText>{t('source.example')}</RiyalText>
      </p>
      <div className="relative overflow-x-auto rounded-input border border-border">
        <table className="w-full" aria-describedby={id}>
          <caption className="sr-only">{t('source.caption')}</caption>
          <thead className="bg-muted text-xs text-muted-foreground">
            <tr>
              {(['choice', 'absence', 'overtime'] as const).map((head) => (
                <th key={head} scope="col" className="px-3 py-2 text-start font-medium">
                  {t(`source.${head}`)}
                </th>
              ))}
              <th scope="col" className="px-3 py-2 text-end font-medium">{t('source.pay')}</th>
            </tr>
          </thead>
          <tbody>
            {CHOICES.map((choice) => (
              <tr key={choice} className="border-t border-border">
                <th scope="row" className="px-3 py-2 text-start font-normal">{t(`source.name.${choice}`)}</th>
                <td className="px-3 py-2">{t(`source.absenceOf.${choice}`)}</td>
                <td className="px-3 py-2">{t(`source.overtimeOf.${choice}`)}</td>
                <td className="px-3 py-2 text-end font-semibold tabular-nums">
                  <bdi dir="ltr">{PAID[choice]}</bdi>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <details open={upgradeOpen} className="rounded-input border border-border px-3">
        <summary className="cursor-pointer rounded-input py-3 font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring">
          {t('source.upgrade.title')}
        </summary>
        <div className="flex flex-col gap-3 pb-3">
          <p>{t('source.upgrade.intro')}</p>
          <ul className="flex list-disc flex-col gap-1 ps-5">
            {STEPS.map((step) => (
              <li key={step}>{t(`source.upgrade.${step}`)}</li>
            ))}
          </ul>
          <p className="text-muted-foreground">{t('source.upgrade.example')}</p>
          <dl className="flex flex-col divide-y divide-border">
            {UPGRADE.map(([key, amount]) => (
              <div key={key} className="flex flex-wrap justify-between gap-x-4 py-1.5">
                <dt>{t(`source.upgrade.${key}`)}</dt>
                <dd className="font-semibold tabular-nums">
                  <bdi dir="ltr">{amount}</bdi>
                </dd>
              </div>
            ))}
          </dl>
        </div>
      </details>
    </div>
  );
}
