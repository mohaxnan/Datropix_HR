import { useDateFormatters } from '@/lib/date';
import { holidayEnd, holidayLength } from './holidaysModel';
import { dayWords } from './leaveModel';
import type { Holiday } from './leaveTypes';
import { useLeaveTranslation } from './useLeaveTranslation';

/** «٢٣ سبتمبر» or «من ٢٠ مارس إلى ٢٣ مارس (٤ أيام)» — Hijri and Gregorian per the display setting. */
export function useHolidayDates() {
  const { t } = useLeaveTranslation();
  const dates = useDateFormatters();
  return (holiday: Pick<Holiday, 'holiday_date' | 'end_date'>) => {
    const length = holidayLength(holiday);
    return length === 1
      ? dates.civil(holiday.holiday_date)
      : t('holidays.range', {
          from: dates.civil(holiday.holiday_date),
          to: dates.civil(holidayEnd(holiday)),
          days: t('common.days', dayWords(length)),
        });
  };
}
