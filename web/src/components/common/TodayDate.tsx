import { useTranslation } from 'react-i18next';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';

/**
 * Shell display of today's date in the user's date settings (default: Hijri Umm al-Qura + Gregorian) and the
 * active language. Hidden below `sm`, where the top bar has no room; the label is for screen readers only.
 */
export function TodayDate() {
  const { t } = useTranslation();
  const today = useTodayCivilDate();
  const { civil } = useDateFormatters();
  return (
    <p className="hidden text-sm text-muted-foreground sm:block" data-testid="today-date">
      <span className="sr-only">{t('today.label')}</span>{' '}
      <time dateTime={today}>{civil(today)}</time>
    </p>
  );
}
