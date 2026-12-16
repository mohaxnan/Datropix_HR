import { InlineMessage } from '@/components/ui/field';
import { useAdminTranslation } from '@/lib/useAdminTranslation';

const CHOICES = ['EIGHT_OR_CONTRACT', 'CONTRACT'] as const;

/**
 * What the two choices of `payroll.overtime_day_hours` pay (T-0218): the worked example of
 * `knowledge/overtime-hourly-wage.md`, which the server has as a test. Fixed figures, nothing is calculated here.
 */
export function OvertimeDayHelp({ value }: { value: unknown }) {
  const { t } = useAdminTranslation();
  return (
    <div className="flex max-w-2xl flex-col gap-3 text-sm">
      <p className="text-muted-foreground">{t('settings.overtime_day.example')}</p>
      <div className="relative overflow-x-auto rounded-input border border-border">
        <table className="w-full">
          <caption className="sr-only">{t('settings.overtime_day.caption')}</caption>
          <thead className="bg-muted text-xs text-muted-foreground">
            <tr>
              <th scope="col" className="px-3 py-2 text-start font-medium">{t('settings.overtime_day.choice')}</th>
              <th scope="col" className="px-3 py-2 text-start font-medium">{t('settings.overtime_day.hours')}</th>
              <th scope="col" className="px-3 py-2 text-end font-medium">{t('settings.overtime_day.pay')}</th>
            </tr>
          </thead>
          <tbody>
            {CHOICES.map((choice) => (
              <tr key={choice} className="border-t border-border">
                <th scope="row" className="px-3 py-2 text-start font-normal">{t(`settings.value.overtime_day.${choice}`)}</th>
                <td className="px-3 py-2 tabular-nums">{t(`settings.overtime_day.hoursOf.${choice}`)}</td>
                <td className="px-3 py-2 text-end font-semibold whitespace-nowrap tabular-nums">{t(`settings.overtime_day.payOf.${choice}`)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="text-muted-foreground">{t('settings.overtime_day.same')}</p>
      <div role="status">{value === 'CONTRACT' ? <OvertimeDayWarning /> : null}</div>
    </div>
  );
}

/** Days longer than 8 hours: not confirmed by a labour lawyer. */
export function OvertimeDayWarning() {
  const { t } = useAdminTranslation();
  return <InlineMessage tone="warning">{t('settings.overtime_day.lawyer')}</InlineMessage>;
}

/** What a change of the rule does to the runs that exist already. */
export function OvertimeDayRuns() {
  const { t } = useAdminTranslation();
  return (
    <InlineMessage>
      <p className="font-semibold">{t('settings.overtime_day.runs.title')}</p>
      <ul className="list-disc ps-5">
        <li>{t('settings.overtime_day.runs.calculated')}</li>
        <li>{t('settings.overtime_day.runs.sent')}</li>
        <li>{t('settings.overtime_day.runs.locked')}</li>
      </ul>
    </InlineMessage>
  );
}
