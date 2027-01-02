import { useMonthLabel } from '@/modules/time/timeUi';
import { usePeriod } from './landing/parts';
import { PaidDifferenceDays } from './PaidDifferenceDays';
import { formatHours } from './payrollModel';
import type { Payslip } from './payrollTypes';
import { Sar } from './payrollUi';
import { usePayrollTranslation } from './usePayrollTranslation';

/** Where the attendance of this salary came from and what of it counted (T-0149). Nothing for a payslip from before. */
export function AttendanceFacts({ payslip }: { payslip: Pick<Payslip, 'facts'> }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const period = usePeriod();
  const { attendance, early_leave_minutes: early = 0, short_minutes: short = 0 } = payslip.facts;
  if (!attendance) return null;
  const { window: days } = attendance;
  const trial = attendance.source === 'CONFIRMED_SHEET' && attendance.sheets.some((sheet) => sheet.version_no === null);
  const facts = [
    { key: 'excusedDays', value: attendance.excused_days },
    { key: 'excusedMinutes', value: attendance.excused_minutes },
    { key: 'early', value: early },
    { key: 'short', value: short },
    { key: 'waiting', value: attendance.overtime_waiting_minutes },
  ].filter(({ value }) => value > 0);
  const found = attendance.exempt;
  const exempt = found
    ? [
        { key: 'absent', value: found.absent_x100 / 100 },
        { key: 'late', value: found.late_minutes },
        { key: 'early', value: found.early_leave_minutes },
        { key: 'short', value: found.short_minutes },
        { key: 'missing', value: found.missing_punch_days },
      ].filter(({ value }) => value > 0)
    : [];
  return (
    <div className="mt-2 flex flex-col gap-1 text-sm">
      {facts.length > 0 ? (
        <dl className="grid grid-cols-2 gap-x-6 gap-y-1 sm:grid-cols-4">
          {facts.map(({ key, value }) => (
            <div key={key}>
              <dt className="text-muted-foreground">{t(`fact.${key}`)}</dt>
              <dd className="tabular-nums">{key === 'waiting' ? <bdi dir="ltr">{formatHours(value)}</bdi> : value}</dd>
            </div>
          ))}
        </dl>
      ) : null}
      {found ? (
        <section aria-label={t('fact.exempt.title')} className="my-1 rounded-input bg-muted px-3 py-2">
          <p className="font-medium">{t('fact.exempt.title')}</p>
          <p className="text-xs text-muted-foreground">{t('fact.exempt.days', { count: found.days })}</p>
          {exempt.length > 0 ? (
            <dl className="mt-2 grid grid-cols-2 gap-x-6 gap-y-1 sm:grid-cols-4">
              {exempt.map(({ key, value }) => (
                <div key={key}>
                  <dt className="text-muted-foreground">{t(`fact.${key}`)}</dt>
                  <dd className="tabular-nums">{value}</dd>
                </div>
              ))}
            </dl>
          ) : null}
        </section>
      ) : null}
      <p className="text-xs text-muted-foreground">{t(`fact.source.${trial ? 'OPEN' : attendance.source}`)}</p>
      {days ? <p className="text-xs text-muted-foreground">{t('fact.window', { days: period.full(days) })}</p> : null}
      {days?.not_counted?.length ? (
        <p className="text-xs text-warning-fg">
          {t('fact.notCounted')} {days.not_counted.map(period.full).join(t('landing.health.join'))}
        </p>
      ) : null}
      {days?.not_taken ? (
        <p className="text-xs text-warning-fg">
          {t('fact.notTaken')} <Sar halalas={days.not_taken} unit />
        </p>
      ) : null}
      {attendance.left_out ? <p className="text-xs text-muted-foreground">{t('fact.leftOut')}</p> : null}
      {attendance.differences
        .filter(({ amount }) => amount === 0)
        .map(({ month, by_hand }) => (
          <p key={month} className="text-xs text-muted-foreground">
            {t(by_hand ? 'fact.onlyByHand' : 'fact.noAmount', { month: monthLabel(month) })}
          </p>
        ))}
      <PaidDifferenceDays differences={attendance.differences} />
    </div>
  );
}
