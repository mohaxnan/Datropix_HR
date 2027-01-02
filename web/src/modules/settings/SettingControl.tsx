import { formatMonthDay, parseMonthDay } from '@datropix/date-utils';
import type { TFunction } from 'i18next';
import { type ReactNode, Suspense, lazy, useId } from 'react';
import { MonthDayPicker, monthDayWords } from '@/components/common/MonthDayPicker';
import { Button } from '@/components/ui/button';
import { Input, Select } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { toLatinDigits } from '@/lib/digits';
import { formatSar } from '@/modules/payroll/payrollModel';
import { OvertimeDayHelp } from './OvertimeDayHelp';
import { RamadanRanges, ramadanHijriYear } from './RamadanRanges';
import {
  CHOICES,
  DATE_KEYS,
  LEAVE_TYPES_KEY,
  ATTENDANCE_SOURCE_KEY,
  MONTH_DAY_KEYS,
  NO_LIMIT,
  MONEY_KEYS,
  OVERTIME_DAY_KEY,
  PUNCH_REMINDER_KEYS,
  RAMADAN_KEY,
  REQUEST_WINDOW_KEYS,
  SHORT_ABSENCE_LIMIT_KEY,
  type SettingView,
  i18nKeyOf,
  ramadanRows,
  timeZoneKey,
  timeZones,
  weekdaysFrom,
} from './settingsModel';
import { useAdminTranslation } from '@/lib/useAdminTranslation';

/** Integer field text → number when it is a whole number (Arabic-Indic digits converted), else the text. */
export function integerInput(text: string): number | string {
  const value = toLatinDigits(text).trim();
  return /^-?[0-9]+$/.test(value) ? Number(value) : value;
}

type Translate = TFunction<'admin'>;

/** Names of the company's leave types by code, in the order of the server. */
export type LeaveTypeNames = ReadonlyMap<string, string>;

// With the payroll texts: read only where this setting is shown.
const AttendanceSourceHelp = lazy(() => import('@/modules/payroll/AttendanceSourceHelp').then((m) => ({ default: m.AttendanceSourceHelp })));

/** A setting value as words, in the active language (for "Default: …" and read-only values). */
export function formatSettingValue(t: Translate, key: string, value: unknown, leaveTypes?: LeaveTypeNames | null): string {
  if (value === null || value === undefined || value === '') return t('settings.value.none');
  if (REQUEST_WINDOW_KEYS.has(key) && typeof value === 'number') {
    const side = key.endsWith('past_days') ? 'past' : 'future';
    if (value < 0) return t('settings.value.request_window.none');
    if (value === 0) return t(`settings.value.request_window.${side}_today`);
    return t(`settings.value.request_window.${side}`, { count: value });
  }
  const choice = CHOICES[key];
  if (choice && (typeof value === 'string' || typeof value === 'number')) {
    return t(`settings.value.${choice.i18n}.${value}`, { defaultValue: String(value) });
  }
  if (key === SHORT_ABSENCE_LIMIT_KEY && typeof value === 'number') {
    if (value === 0) return t('settings.value.short_absence_limit.none');
    const hours = `${Math.floor(value / 60)}:${String(value % 60).padStart(2, '0')}`;
    return t('settings.value.short_absence_limit.minutes', { minutes: value, hours });
  }
  if (PUNCH_REMINDER_KEYS.has(key) && typeof value === 'number') {
    if (value === 0) return t('settings.value.punch_reminder.off');
    return t(`settings.value.punch_reminder.${key.includes('.after_') ? 'after' : 'before'}`, { count: value });
  }
  if (MONEY_KEYS.has(key) && typeof value === 'number') return t('settings.value.sar', { amount: formatSar(value) });
  if (key === 'loans.max_wage_multiple' && typeof value === 'number') {
    return value === 0 ? t('settings.value.wage_multiple.none') : t('settings.value.wage_multiple.salaries', { count: value });
  }
  if (key === 'work.week_start' && typeof value === 'number') return t(`settings.weekday.${value}`);
  if (MONTH_DAY_KEYS.has(key) && typeof value === 'string') {
    const day = parseMonthDay(value);
    return day ? monthDayWords(t, day) : value;
  }
  if (key === 'work.weekend_days' && Array.isArray(value)) {
    if (value.length === 0) return t('settings.value.none');
    return value.map((day) => t(`settings.weekday.${String(day)}`)).join(t('settings.list_separator', { defaultValue: ', ' }));
  }
  if (typeof value === 'boolean') return t(`settings.value.${String(value)}`);
  if (key === RAMADAN_KEY && Array.isArray(value)) {
    const rows = ramadanRows(value);
    if (rows.length === 0) return t('settings.value.none');
    return rows
      .map((row) => {
        const year = ramadanHijriYear(row.from);
        return t('settings.ramadan.range', {
          year: year === null ? t('settings.ramadan.unknown_year') : t('settings.ramadan.hijri_year', { year }),
          from: row.from,
          to: row.to,
          interpolation: { escapeValue: false },
        });
      })
      .join(t('settings.list_separator', { defaultValue: ', ' }));
  }
  if (key === LEAVE_TYPES_KEY && Array.isArray(value)) {
    if (value.length === 0) return t('settings.leave_types.none');
    return value.map((code) => leaveTypes?.get(String(code)) ?? String(code)).join(t('settings.list_separator', { defaultValue: ', ' }));
  }
  if (Array.isArray(value)) return value.join(', ');
  return String(value);
}

interface SettingControlProps {
  setting: SettingView;
  value: unknown;
  isDefault: boolean;
  /** Week start currently shown (orders the weekend chips). */
  weekStart: number;
  /** The caller may not change this key: the value is shown as text, not as a disabled control (spec 08 §2.2). */
  readOnly: boolean;
  /** A save is running: controls stay but are disabled. */
  busy?: boolean;
  /** Error code from the server (`INVALID_VALUE`, `OUT_OF_RANGE`…). */
  errorCode?: string;
  onChange: (value: unknown) => void;
  onRestoreDefault: () => void;
  /** Extra lines under the default ("affects", last change — spec 08 §2.2); part of the description. */
  details?: ReactNode;
  /** For the setting that lists leave types; null = their names could not be read. */
  leaveTypes?: LeaveTypeNames | null;
  /** Brief highlight after arriving from search (a ring, no motion). */
  highlighted?: boolean;
}

/** One setting: label, description, control, default, "changed" marker and restore (ux/02 §4). */
export function SettingControl({
  setting,
  value,
  isDefault,
  weekStart,
  readOnly,
  busy = false,
  errorCode,
  onChange,
  onRestoreDefault,
  details,
  leaveTypes,
  highlighted = false,
}: SettingControlProps) {
  const { t, i18n } = useAdminTranslation();
  const id = useId();
  const labelId = `${id}-label`;
  const descId = `${id}-desc`;
  const metaId = `${id}-meta`;
  const errorId = `${id}-error`;
  const detailsId = `${id}-details`;
  const known = i18nKeyOf(setting.key);
  const label = t(`settings.key.${known}.label`, { defaultValue: setting.key });
  const description = t(`settings.key.${known}.desc`, { defaultValue: '' });
  const describedBy = [description ? descId : null, metaId, details ? detailsId : null, errorCode ? errorId : null]
    .filter(Boolean)
    .join(' ');
  const boxClasses = cn(
    'flex flex-col gap-2 rounded-input border-b border-border pb-6 last:border-b-0',
    highlighted && 'ring-2 ring-ring ring-offset-4 ring-offset-background',
  );
  const invalid = errorCode ? true : undefined;
  const common = { id, 'aria-describedby': describedBy, 'aria-invalid': invalid, disabled: busy };
  const radioLike = (CHOICES[setting.key]?.values.length ?? 0) > 1 && !CHOICES[setting.key]?.list;
  const groupLike =
    radioLike ||
    setting.key === 'work.weekend_days' ||
    setting.key === LEAVE_TYPES_KEY ||
    setting.key === RAMADAN_KEY ||
    MONTH_DAY_KEYS.has(setting.key) ||
    REQUEST_WINDOW_KEYS.has(setting.key);

  const control = renderControl();

  const meta = (
    <p id={metaId} className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
      <span>{t('settings.default', { value: formatSettingValue(t, setting.key, setting.default_value, leaveTypes) })}</span>
      {!isDefault ? (
        <span className="rounded-badge border border-info-border bg-info-bg px-2 py-0.5 font-medium text-info-fg">
          {t('settings.changed')}
        </span>
      ) : null}
    </p>
  );

  const body = (
    <>
      {description ? (
        <p id={descId} className="text-sm text-muted-foreground">
          {description}
        </p>
      ) : null}
      {control}
      {(setting.key === SHORT_ABSENCE_LIMIT_KEY || PUNCH_REMINDER_KEYS.has(setting.key)) && !readOnly && typeof value === 'number' ? (
        <p className="text-sm">{formatSettingValue(t, setting.key, value)}</p>
      ) : null}
      {setting.key === OVERTIME_DAY_KEY ? <OvertimeDayHelp value={value} /> : null}
      {setting.key === ATTENDANCE_SOURCE_KEY ? (
        <Suspense fallback={<p className="text-sm text-muted-foreground">{t('settings.attendance_source.loading')}</p>}>
          <AttendanceSourceHelp />
        </Suspense>
      ) : null}
      <div className="flex flex-wrap items-center gap-3">
        {meta}
        {!isDefault && !readOnly ? (
          <Button
            type="button"
            variant="link"
            size="sm"
            className="h-auto px-0"
            onClick={onRestoreDefault}
            disabled={busy}
          >
            {t('settings.reset_default')}
            <span className="sr-only">: {label}</span>
          </Button>
        ) : null}
      </div>
      {details ? (
        <div id={detailsId} className="flex flex-col gap-1 text-xs text-muted-foreground">
          {details}
        </div>
      ) : null}
      {errorCode ? (
        <p id={errorId} className="text-xs font-medium text-danger-fg">
          {t(`settings.key.${known}.error.${errorCode}`, {
            defaultValue: t(`settings.error.${errorCode}`, { defaultValue: t('settings.error.generic') }),
          })}
        </p>
      ) : null}
    </>
  );

  if (readOnly) {
    // Text, not a disabled control: stays readable and in reading order. Focusable (-1) so arriving
    // from search can move focus here (spec 08 §1).
    return (
      <div
        className={cn(boxClasses, 'outline-none focus-visible:ring-2 focus-visible:ring-ring')}
        role="group"
        aria-labelledby={labelId}
        aria-describedby={describedBy}
        tabIndex={-1}
        data-setting={setting.key}
      >
        <p id={labelId} className="font-medium">
          {label}
        </p>
        {body}
      </div>
    );
  }
  if (groupLike) {
    return (
      <fieldset
        className={boxClasses}
        aria-describedby={describedBy}
        aria-invalid={invalid}
        data-setting={setting.key}
      >
        <legend className="mb-1 font-medium">{label}</legend>
        {body}
      </fieldset>
    );
  }
  return (
    <div className={boxClasses} data-setting={setting.key}>
      <label htmlFor={id} className="font-medium">
        {label}
      </label>
      {body}
    </div>
  );

  function renderControl() {
    if (setting.key === RAMADAN_KEY) {
      return (
        <RamadanRanges
          id={id}
          value={value}
          readOnly={readOnly}
          busy={busy}
          describedBy={describedBy}
          onChange={onChange}
        />
      );
    }
    if (readOnly) {
      return (
        <p id={id} className="text-sm">
          {formatSettingValue(t, setting.key, value, leaveTypes)}
        </p>
      );
    }
    if (REQUEST_WINDOW_KEYS.has(setting.key)) {
      // "No limit" (-1) or a number of days; choosing a number starts from the saved one, else empty to type.
      const limited = value !== NO_LIMIT;
      const saved = typeof setting.value === 'number' && setting.value >= 0 ? setting.value : '';
      return (
        <div className="flex flex-col gap-3">
          <div className="flex flex-wrap gap-x-6 gap-y-2">
            <label className="inline-flex min-h-(--control-height) items-center gap-2 text-sm">
              <input type="radio" name={id} checked={!limited} disabled={busy} onChange={() => onChange(NO_LIMIT)} className="size-4 accent-primary" />
              {t('settings.value.request_window.none')}
            </label>
            <label className="inline-flex min-h-(--control-height) items-center gap-2 text-sm">
              <input type="radio" name={id} checked={limited} disabled={busy} onChange={() => onChange(saved)} className="size-4 accent-primary" />
              {t('settings.value.request_window.limited')}
            </label>
          </div>
          {limited ? (
            <div className="flex flex-col gap-1.5">
              <label htmlFor={`${id}-days`} className="text-sm">
                {t('settings.value.request_window.days')}
              </label>
              <Input
                id={`${id}-days`}
                aria-describedby={describedBy}
                aria-invalid={invalid}
                disabled={busy}
                type="text"
                inputMode="numeric"
                dir="ltr"
                autoComplete="off"
                value={value === null || value === undefined ? '' : String(value)}
                onChange={(event) => onChange(integerInput(event.target.value))}
                className="max-w-40 tabular-nums"
              />
              {typeof value === 'number' ? <p className="text-sm">{formatSettingValue(t, setting.key, value)}</p> : null}
            </div>
          ) : null}
        </div>
      );
    }
    const choice = CHOICES[setting.key];
    if (choice && radioLike) {
      return (
        <div className="flex flex-wrap gap-x-6 gap-y-2">
          {choice.values.map((option) => (
            <label key={option} className="inline-flex min-h-(--control-height) items-center gap-2 text-sm">
              <input
                type="radio"
                name={id}
                value={option}
                checked={value === option}
                disabled={busy}
                onChange={() => onChange(option)}
                className="size-4 accent-primary"
              />
              {t(`settings.value.${choice.i18n}.${option}`)}
            </label>
          ))}
        </div>
      );
    }
    if (choice) {
      return (
        <Select {...common} value={String(value)} onChange={(event) => onChange(event.target.value)} className="max-w-sm">
          {choice.values.map((option) => (
            <option key={option} value={option}>
              {t(`settings.value.${choice.i18n}.${option}`)}
            </option>
          ))}
        </Select>
      );
    }
    if (setting.key === 'general.timezone') {
      return (
        <Select
          {...common}
          value={String(value)}
          onChange={(event) => onChange(event.target.value)}
          className="max-w-sm"
        >
          {timeZones(String(value)).map((zone) => {
            const key = `settings.tz.${timeZoneKey(zone)}`;
            const city = i18n.exists(key, { ns: 'admin' }) ? t(key as never) : null;
            return (
              <option key={zone} value={zone} dir={city ? undefined : 'ltr'}>
                {city ? `${city} (${zone})` : zone}
              </option>
            );
          })}
        </Select>
      );
    }
    if (MONTH_DAY_KEYS.has(setting.key)) {
      // A stored value the screen cannot read starts the lists at 1 January (the server's default).
      return (
        <MonthDayPicker
          value={(typeof value === 'string' ? parseMonthDay(value) : null) ?? { month: 1, day: 1 }}
          onChange={(day) => onChange(formatMonthDay(day))}
          disabled={busy}
          describedBy={describedBy}
          invalid={!!errorCode}
          name={setting.key}
        />
      );
    }
    if (setting.key === 'work.week_start') {
      return (
        <Select
          {...common}
          value={String(value)}
          onChange={(event) => onChange(Number(event.target.value))}
          className="max-w-sm"
        >
          {[1, 2, 3, 4, 5, 6, 7].map((day) => (
            <option key={day} value={day}>
              {t(`settings.weekday.${day}`)}
            </option>
          ))}
        </Select>
      );
    }
    if (setting.key === 'work.weekend_days') {
      const selected = new Set(Array.isArray(value) ? (value as number[]) : []);
      return (
        <div className="flex flex-wrap gap-2">
          {weekdaysFrom(weekStart).map((day) => {
            const on = selected.has(day);
            return (
              <button
                key={day}
                type="button"
                aria-pressed={on}
                disabled={busy}
                onClick={() => {
                  const next = new Set(selected);
                  if (on) next.delete(day);
                  else next.add(day);
                  onChange([...next].sort((a, b) => a - b));
                }}
                className={cn(
                  'inline-flex h-(--control-height) items-center rounded-badge border px-4 text-sm font-medium outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background disabled:cursor-not-allowed disabled:opacity-60',
                  on
                    ? 'border-primary bg-primary text-primary-foreground'
                    : 'border-input bg-card text-foreground hover:bg-accent',
                )}
              >
                {t(`settings.weekday.${day}`)}
              </button>
            );
          })}
        </div>
      );
    }
    if (setting.key === LEAVE_TYPES_KEY && leaveTypes) {
      const selected = Array.isArray(value) ? value.map(String) : [];
      // A chosen type that the list does not hold stays visible, so that it can be taken out.
      const codes = [...leaveTypes.keys(), ...selected.filter((code) => !leaveTypes.has(code))];
      return (
        <div className="flex flex-wrap gap-x-6 gap-y-1">
          {codes.map((code) => (
            <label key={code} className="inline-flex min-h-(--control-height) items-center gap-2 text-sm">
              <input
                type="checkbox"
                checked={selected.includes(code)}
                disabled={busy}
                onChange={(event) => onChange(codes.filter((other) => (other === code ? event.target.checked : selected.includes(other))))}
                className="size-4 accent-primary"
              />
              {leaveTypes.get(code) ?? code}
            </label>
          ))}
        </div>
      );
    }
    if (setting.key === LEAVE_TYPES_KEY) {
      return (
        <p id={id} className="text-sm text-muted-foreground">
          {t(leaveTypes === null ? 'settings.leave_types.failed' : 'settings.leave_types.loading')}
        </p>
      );
    }
    if (setting.value_type === 'INTEGER') {
      return (
        <Input
          {...common}
          // Text + numeric keyboard, not type="number": a number input empties itself on Arabic-Indic
          // digits; here they are converted to 0–9. A non-integer stays text and the server rejects it.
          type="text"
          inputMode="numeric"
          dir="ltr"
          autoComplete="off"
          value={value === null || value === undefined ? '' : String(value)}
          onChange={(event) => onChange(integerInput(event.target.value))}
          className="max-w-40 tabular-nums"
        />
      );
    }
    if (setting.value_type === 'STRING') {
      return (
        <Input
          {...common}
          type={DATE_KEYS.has(setting.key) ? 'date' : 'text'}
          value={typeof value === 'string' ? value : ''}
          onChange={(event) => onChange(event.target.value)}
          className="max-w-sm"
        />
      );
    }
    if (setting.value_type === 'BOOLEAN') {
      return (
        <input
          {...common}
          type="checkbox"
          checked={value === true}
          onChange={(event) => onChange(event.target.checked)}
          className="size-5 accent-primary"
        />
      );
    }
    // A list setting the screen doesn't know yet: shown, not editable.
    return (
      <p id={id} className="text-sm">
        {t('settings.other_value', { value: formatSettingValue(t, setting.key, value) })}
      </p>
    );
  }
}
