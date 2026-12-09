import { useTranslation } from 'react-i18next';
import { cn } from '@/lib/utils';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';

/** Where the date is shown; exactly one placement is visible at any width (the breakpoint is `sm` = 640px). */
export type TodayDatePlacement = 'topbar' | 'menu';

const placementClasses: Record<TodayDatePlacement, string> = {
  // From `sm` up the top bar has room next to the status badge and the language menu.
  topbar: 'hidden sm:block',
  // Below `sm` the top bar has no room, so the mobile menu drawer shows it instead (T-0060).
  menu: 'block border-b border-sidebar-border px-4 py-3 sm:hidden',
};

/**
 * Shell display of today's date in the user's date settings (default: Hijri Umm al-Qura + Gregorian) and the
 * active language. Same text and screen-reader label in every placement; the label is for screen readers only.
 */
export function TodayDate({ placement = 'topbar' }: { placement?: TodayDatePlacement }) {
  const { t } = useTranslation();
  const today = useTodayCivilDate();
  const { civil } = useDateFormatters();
  return (
    <p
      className={cn('text-sm text-muted-foreground', placementClasses[placement])}
      data-testid={placement === 'topbar' ? 'today-date' : 'today-date-menu'}
    >
      <span className="sr-only">{t('today.label')}</span>{' '}
      <time dateTime={today}>{civil(today)}</time>
    </p>
  );
}
