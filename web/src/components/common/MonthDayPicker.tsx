import { type MonthDay, lastDayEveryYear, withMonth } from '@datropix/date-utils';
import type { TFunction } from 'i18next';
import { useId } from 'react';
import { useTranslation } from 'react-i18next';
import { Select } from '@/components/ui/field';

const MONTHS = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12] as const;

/** "1 يوليو" / "1 July": a day of every year in words (day then Gregorian month name, `common:monthDay.month`). */
export function monthDayWords(t: TFunction, value: MonthDay): string {
  return `${value.day} ${t(`monthDay.month.${value.month}`, { ns: 'common' })}`;
}

/**
 * A day of every year (no year): a Gregorian month and a day in it, two labelled lists. February stops at 28 so the
 * day exists every year (T-0252 S3, the server's rule); a month change keeps the day within the new month. Put it
 * inside a fieldset whose legend names what the day is.
 */
export function MonthDayPicker({
  value,
  onChange,
  disabled = false,
  describedBy,
  invalid = false,
  name,
}: {
  value: MonthDay;
  onChange: (value: MonthDay) => void;
  disabled?: boolean;
  describedBy?: string;
  invalid?: boolean;
  /** Prefix of the two lists' names (forms and tests). */
  name?: string;
}) {
  const { t } = useTranslation();
  const id = useId();
  const days = Array.from({ length: lastDayEveryYear(value.month) }, (_, index) => index + 1);
  const common = { disabled, 'aria-describedby': describedBy, 'aria-invalid': invalid ? true : undefined } as const;
  // u675-6: why the list stops at 28 is read with the day list.
  const februaryId = `${id}-february`;
  const dayDescribedBy = [describedBy, value.month === 2 ? februaryId : null].filter(Boolean).join(' ') || undefined;
  return (
    <div className="flex flex-wrap gap-3">
      <div className="flex flex-col gap-1.5">
        <label htmlFor={`${id}-day`} className="text-sm">
          {t('monthDay.day')}
        </label>
        <Select
          {...common}
          aria-describedby={dayDescribedBy}
          id={`${id}-day`}
          name={name ? `${name}-day` : undefined}
          className="w-24 tabular-nums"
          value={value.day}
          onChange={(event) => onChange({ month: value.month, day: Number(event.target.value) })}
        >
          {days.map((day) => (
            <option key={day} value={day}>
              {day}
            </option>
          ))}
        </Select>
      </div>
      <div className="flex flex-col gap-1.5">
        <label htmlFor={`${id}-month`} className="text-sm">
          {t('monthDay.monthLabel')}
        </label>
        <Select
          {...common}
          id={`${id}-month`}
          name={name ? `${name}-month` : undefined}
          className="w-40"
          value={value.month}
          onChange={(event) => onChange(withMonth(value, Number(event.target.value)))}
        >
          {MONTHS.map((month) => (
            <option key={month} value={month}>
              {t(`monthDay.month.${month}`)}
            </option>
          ))}
        </Select>
      </div>
      {value.month === 2 ? <p id={februaryId} className="basis-full text-xs text-muted-foreground">{t('monthDay.february')}</p> : null}
    </div>
  );
}
