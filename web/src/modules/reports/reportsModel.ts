import type { ReportFilters } from './reportsApi';

/** The filter fields a report page offers (each report its own subset). */
export type FilterField = 'from' | 'to' | 'as_of' | 'legal_entity_id' | 'org_unit_id' | 'within_days';

/** Short, readable URL names (`/reports/attendance?from=…&unit=…`). */
const URL_NAMES: Record<keyof ReportFilters, string> = {
  from: 'from',
  to: 'to',
  as_of: 'as_of',
  legal_entity_id: 'entity',
  org_unit_id: 'unit',
  within_days: 'within',
  run_id: 'run',
};

const FILTER_KEYS: ReadonlyArray<keyof ReportFilters> = ['from', 'to', 'as_of', 'legal_entity_id', 'org_unit_id', 'within_days', 'run_id'];

const CIVIL_DATE = /^\d{4}-\d{2}-\d{2}$/;
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
export const WITHIN_DAYS_MIN = 1;
export const WITHIN_DAYS_MAX = 365;

/** Reads the filters from `?query`. A malformed value is dropped (the server default applies). */
export function readFilters(search: string): ReportFilters {
  const params = new URLSearchParams(search);
  const date = (key: keyof ReportFilters) => {
    const value = params.get(URL_NAMES[key]) ?? '';
    return CIVIL_DATE.test(value) ? value : undefined;
  };
  const id = (key: keyof ReportFilters) => {
    const value = params.get(URL_NAMES[key]) ?? '';
    return UUID.test(value) ? value : undefined;
  };
  const within = Number(params.get(URL_NAMES.within_days) ?? '');
  return {
    from: date('from'),
    to: date('to'),
    as_of: date('as_of'),
    legal_entity_id: id('legal_entity_id'),
    org_unit_id: id('org_unit_id'),
    within_days: Number.isInteger(within) && within >= WITHIN_DAYS_MIN && within <= WITHIN_DAYS_MAX ? within : undefined,
    run_id: id('run_id'),
  };
}

/** The filters as `?query` ('' when none), in a stable order. */
export function filtersQuery(filters: ReportFilters): string {
  const params = new URLSearchParams();
  for (const key of FILTER_KEYS) {
    const value = filters[key];
    if (value !== undefined && value !== '') params.set(URL_NAMES[key], String(value));
  }
  const text = params.toString();
  return text ? `?${text}` : '';
}

/** The form's text values → filters, or the field errors (i18n keys). */
export function validateFilters(
  values: Partial<Record<FilterField, string>>,
): { ok: true; filters: ReportFilters } | { ok: false; errors: Partial<Record<FilterField, string>> } {
  const errors: Partial<Record<FilterField, string>> = {};
  const text = (key: FilterField) => (values[key] ?? '').trim() || undefined;
  const from = text('from');
  const to = text('to');
  if (from && to && from > to) errors.to = 'filters.fromAfterTo';
  let within: number | undefined;
  const withinText = text('within_days');
  if (withinText) {
    within = Number(withinText);
    if (!Number.isInteger(within) || within < WITHIN_DAYS_MIN || within > WITHIN_DAYS_MAX) errors.within_days = 'filters.withinRange';
  }
  if (Object.keys(errors).length > 0) return { ok: false, errors };
  return {
    ok: true,
    filters: {
      from,
      to,
      as_of: text('as_of'),
      legal_entity_id: text('legal_entity_id'),
      org_unit_id: text('org_unit_id'),
      within_days: within,
    },
  };
}

// --- numbers -------------------------------------------------------------------------------------

const HALALAS_PER_SAR = 100;
const group = (digits: string) => digits.replace(/\B(?=(\d{3})+(?!\d))/g, ',');

/** Halalas → "12,345.67" (integer arithmetic only, Western digits). */
export function formatSar(halalas: number): string {
  const abs = Math.abs(Math.trunc(halalas));
  const riyals = Math.floor(abs / HALALAS_PER_SAR);
  const cents = abs % HALALAS_PER_SAR;
  return `${halalas < 0 ? '-' : ''}${group(riyals.toString())}.${cents.toString().padStart(2, '0')}`;
}

/** A value × 100 (leave days with 2 decimals; basis points as a percent) → "12.5", "-3", "0.25" (no floating point). */
export function formatX100(value: number): string {
  const abs = Math.abs(Math.trunc(value));
  const whole = Math.floor(abs / 100);
  const fraction = (abs % 100).toString().padStart(2, '0').replace(/0+$/, '');
  return `${value < 0 ? '-' : ''}${group(whole.toString())}${fraction ? `.${fraction}` : ''}`;
}

/** Minutes → "H:MM". */
export function formatMinutes(minutes: number): string {
  return `${Math.floor(minutes / 60)}:${(minutes % 60).toString().padStart(2, '0')}`;
}

/** Share of the largest value, 0–100 (whole percent), for a bar's length. */
export function barPercent(value: number, max: number): number {
  if (max <= 0 || value <= 0) return 0;
  return Math.max(1, Math.round((value / max) * 100));
}
