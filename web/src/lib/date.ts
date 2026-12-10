import {
  DEFAULT_DISPLAY_CALENDAR,
  type DateDisplayOptions,
  type DisplayCalendar,
  type RecordedDate,
  formatCivilDate,
  formatInstant,
  formatRecordedDate,
  todayCivilDate,
} from '@datropix/date-utils';
import { DEFAULT_NUMERALS, type Numerals } from '@datropix/i18n';
import { useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { currentLocale } from '@/app/i18n';

/** Per-user / per-tenant display settings. Defaults until the settings module exists (Phase 2). */
export interface DateDisplaySettings {
  readonly calendar: DisplayCalendar;
  readonly numerals: Numerals;
}

export const DEFAULT_DATE_DISPLAY_SETTINGS: DateDisplaySettings = {
  calendar: DEFAULT_DISPLAY_CALENDAR,
  numerals: DEFAULT_NUMERALS,
};

export interface DateFormatters {
  /** Contract `CivilDate` (`YYYY-MM-DD`). */
  readonly civil: (civilDate: string) => string;
  /** Contract `RecordedDate`: shows the Hijri value as written when the document was Hijri. */
  readonly recorded: (recorded: RecordedDate) => string;
  /** Contract `Timestamp` (UTC instant), shown in Saudi time. */
  readonly instant: (instant: string) => string;
  /** Same as `instant`, with seconds (audit detail). */
  readonly instantPrecise: (instant: string) => string;
}

/** The one way screens format dates: follows the active language and the display settings. */
export function useDateFormatters(settings: DateDisplaySettings = DEFAULT_DATE_DISPLAY_SETTINGS): DateFormatters {
  const { i18n } = useTranslation();
  const locale = currentLocale(i18n);
  const { calendar, numerals } = settings;
  return useMemo(() => {
    const options: DateDisplayOptions = { locale, calendar, numerals };
    return {
      civil: (civilDate) => formatCivilDate(civilDate, options),
      recorded: (recorded) => formatRecordedDate(recorded, options),
      instant: (instant) => formatInstant(instant, options),
      instantPrecise: (instant) => formatInstant(instant, { ...options, withSeconds: true }),
    };
  }, [locale, calendar, numerals]);
}

/** How often the shell re-reads the clock so "today" turns over at midnight without a reload. */
export const TODAY_REFRESH_MS = 60_000;

/**
 * Today's civil date (`YYYY-MM-DD`) in the company time zone (Saudi time until tenant settings exist).
 * Re-checked every minute; the value only changes (and re-renders) when the day changes.
 */
export function useTodayCivilDate(timeZone?: string): string {
  const [today, setToday] = useState(() => todayCivilDate(timeZone));
  useEffect(() => {
    const id = window.setInterval(() => setToday(todayCivilDate(timeZone)), TODAY_REFRESH_MS);
    return () => window.clearInterval(id);
  }, [timeZone]);
  return today;
}
