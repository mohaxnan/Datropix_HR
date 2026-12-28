import type { ApiClient } from '@datropix/api-client';
import { DownloadIcon, PrinterIcon, TableIcon } from 'lucide-react';
import { type FormEvent, type ReactNode, useEffect, useMemo, useState } from 'react';
import { currentLocale } from '@/app/i18n';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { Riyal } from '@/components/common/Riyal';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi, useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { saveBlob } from '@/modules/letters/lettersModel';
import { REPORT_PATHS, type ReportCode, reportSlug } from './paths';
import { type GroupCount, type ReportEmployee, type ReportFilters, reportsApi } from './reportsApi';
import { type FilterField, barPercent, filtersQuery, formatSar, formatX100, readFilters, validateFilters } from './reportsModel';
import { useReportsTranslation } from './useReportsTranslation';

export const thClasses = 'whitespace-nowrap px-3 py-2.5 text-start font-medium';
export const tdClasses = 'whitespace-nowrap px-3 py-2.5 text-start align-top';
export const numClasses = 'whitespace-nowrap px-3 py-2.5 text-end align-top tabular-nums';

/** Arabic or English name by the UI language (falls back to the other when one is empty). */
export function usePickName() {
  const { i18n } = useReportsTranslation();
  const locale = currentLocale(i18n);
  return (ar: string | null | undefined, en: string | null | undefined) =>
    (locale === 'ar' ? ar || en : en || ar) || null;
}

/** Amount in SAR from halalas: "12,345.67 ريال" (digits kept left-to-right inside Arabic text). */
export function Sar({ halalas, unit = true }: { halalas: number; unit?: boolean }) {
  const { t } = useReportsTranslation();
  const amount = formatSar(halalas);
  if (unit) return <Riyal amount={amount} unit={t('sar')} />;
  return (
    <bdi dir="ltr" className="whitespace-nowrap tabular-nums">
      {amount}
    </bdi>
  );
}

/** A count × 100 (leave days) as text. */
export function X100({ value }: { value: number }) {
  return <bdi dir="ltr" className="tabular-nums">{formatX100(value)}</bdi>;
}

/** The employee as a row header: name, then the code on its own line. */
export function EmployeeCell({ employee }: { employee: ReportEmployee }) {
  const pick = usePickName();
  return (
    <th scope="row" className="px-3 py-2.5 text-start align-top font-medium">
      <span className="whitespace-nowrap">{pick(employee.full_name_ar, employee.full_name_en)}</span>
      <span className="block text-xs font-normal text-muted-foreground">
        <bdi dir="ltr" className="font-mono">{employee.employee_code}</bdi>
      </span>
    </th>
  );
}

export function DepartmentCell({ employee }: { employee: ReportEmployee }) {
  const { t } = useReportsTranslation();
  const pick = usePickName();
  return <td className={tdClasses}>{pick(employee.org_unit_name_ar, employee.org_unit_name_en) ?? t('unassigned')}</td>;
}

/** Summary numbers on top of a report. */
export function Tiles({ label, tiles }: { label: string; tiles: ReadonlyArray<{ key: string; label: string; value: ReactNode }> }) {
  return (
    <section aria-label={label} className="mb-6">
      <dl className="grid grid-cols-2 gap-3 md:grid-cols-4 print:grid-cols-4">
        {tiles.map((tile) => (
          <div key={tile.key} className="rounded-card border border-border bg-card p-3">
            <dt className="text-xs text-muted-foreground">{tile.label}</dt>
            <dd className="mt-1 text-lg font-semibold tabular-nums">{tile.value}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

/** A section of a report with its own `<h2>`. */
export function ReportSection({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="mb-6 break-inside-avoid-page">
      <h2 className="mb-3 text-base font-semibold">{title}</h2>
      {children}
    </section>
  );
}

/**
 * A table that scrolls inside its own box on a narrow screen (never the page), keyboard-reachable,
 * and prints in full.
 */
export function ReportTable({ caption, head, children }: { caption: string; head: ReactNode; children: ReactNode }) {
  return (
    <div
      role="region"
      aria-label={caption}
      tabIndex={0}
      className="max-w-full overflow-x-auto rounded-card border border-border outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background print:overflow-visible"
    >
      <table className="w-full text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead className="bg-muted text-muted-foreground">{head}</thead>
        <tbody>{children}</tbody>
      </table>
    </div>
  );
}

export interface Bar {
  id: string;
  label: string;
  value: number;
  /** The value as shown (a count, or an amount in SAR). */
  display: string;
}

/**
 * Horizontal bars in plain HTML/CSS (no chart library). The bar grows from inline-start (right in
 * Arabic); the value is text next to the label, so the list reads the same without the bars.
 */
export function BarChart({ label, bars }: { label: string; bars: readonly Bar[] }) {
  const { t } = useReportsTranslation();
  const max = Math.max(0, ...bars.map((bar) => bar.value));
  return (
    <ul aria-label={label} className="flex flex-col gap-2.5 rounded-card border border-border bg-card p-4">
      {bars.map((bar) => (
        <li key={bar.id} className="flex flex-col gap-1 break-inside-avoid">
          <span className="sr-only">{t('chart.row', { name: bar.label, value: bar.display })}</span>
          <div aria-hidden="true" className="flex items-baseline justify-between gap-3 text-sm">
            <span className="line-clamp-2 min-w-0 break-words" title={bar.label}>{bar.label}</span>
            <bdi dir="ltr" className="font-medium tabular-nums">{bar.display}</bdi>
          </div>
          <div aria-hidden="true" className="h-2 w-full overflow-hidden rounded-badge bg-muted print:border print:border-border">
            <div className="h-full w-(--bar-size) rounded-badge bg-primary" style={{ '--bar-size': `${barPercent(bar.value, max)}%` }} />
          </div>
        </li>
      ))}
    </ul>
  );
}

/** Count per group (entity, nationality, gender, status…) as a two-column table. */
export function GroupTable({ caption, groups }: { caption: string; groups: readonly GroupCount[] }) {
  const { t } = useReportsTranslation();
  const pick = usePickName();
  return (
    <ReportTable
      caption={caption}
      head={
        <tr>
          <th scope="col" className={thClasses}>{t('headcount.group')}</th>
          <th scope="col" className={`${thClasses} text-end`}>{t('col.count')}</th>
        </tr>
      }
    >
      {groups.map((group, index) => (
        <tr key={group.key ?? `none-${index}`} className="border-t border-border">
          <th scope="row" className={`${tdClasses} font-normal`}>{pick(group.name_ar, group.name_en) ?? group.key ?? t('unassigned')}</th>
          <td className={numClasses}>{group.count}</td>
        </tr>
      ))}
    </ReportTable>
  );
}

// --- filters -------------------------------------------------------------------------------------

interface NamedItem {
  id: string;
  name_ar: string;
  name_en: string;
}

/** Items as select options: the name in the active language, sorted by it. */
function useOptions() {
  const pick = usePickName();
  return (items: readonly NamedItem[]) =>
    items.map((item) => ({ id: item.id, name: pick(item.name_ar, item.name_en) ?? item.id })).sort((a, b) => a.name.localeCompare(b.name));
}

/** Legal entities for the filter selects (a failure leaves only "all"). */
export function useEntityOptions() {
  const client = useApiClient();
  const options = useOptions();
  const { state } = useApiLoad(() => reportsApi.legalEntities(client), [client]);
  return state.status === 'ready' ? options(state.data.items) : [];
}

/**
 * Departments for the filter selects: those of `entity`, or all of them without one. Every answer carries
 * the entity it was asked for, so an answer (or a render) of an earlier entity never counts as the list of
 * the present one. Until that list is here, `units` is the last one and `status` says so.
 */
export function useUnitOptions(entity?: string) {
  const client = useApiClient();
  const options = useOptions();
  const { state } = useApiLoad(async () => {
    const { data, ...rest } = await reportsApi.orgUnits(client, entity);
    return { ...rest, data: data && { entity, items: data.items } };
  }, [client, entity]);
  const answer = state.status === 'ready' ? state.data : null;
  const [last, setLast] = useState(answer);
  if (answer && answer !== last) setLast(answer);
  const status = state.status === 'ready' && state.data.entity !== entity ? 'loading' : state.status;
  const shown = answer ?? last;
  return { units: shown ? options(shown.items) : [], status };
}

type FormOptions = ReturnType<typeof useUnitOptions> & { entities: ReturnType<typeof useEntityOptions> };

type FormValues = Partial<Record<FilterField, string>>;

function formValues(filters: ReportFilters): FormValues {
  return {
    from: filters.from ?? '',
    to: filters.to ?? '',
    as_of: filters.as_of ?? '',
    legal_entity_id: filters.legal_entity_id ?? '',
    org_unit_id: filters.org_unit_id ?? '',
    within_days: filters.within_days?.toString() ?? '',
  };
}

const DATE_FIELDS: ReadonlyArray<{ field: DateField; label: string }> = [
  { field: 'from', label: 'filters.from' },
  { field: 'to', label: 'filters.to' },
  { field: 'as_of', label: 'filters.asOf' },
];

type DateField = 'from' | 'to' | 'as_of';

/** What an empty date filter means, per report (the defaults written in the contract). */
const DEFAULT_HINTS: Partial<Record<ReportCode, Partial<Record<DateField, string>>>> = {
  ATTENDANCE: { from: 'filters.default.monthOfYesterday', to: 'filters.default.yesterday' },
  DISCIPLINE: { from: 'filters.default.yearStart', to: 'filters.default.today' },
  EOS_LIABILITY: { as_of: 'filters.default.today' },
  HEADCOUNT: { as_of: 'filters.default.today', from: 'filters.default.elevenMonths', to: 'filters.default.sameAsOf' },
  LEAVE: { as_of: 'filters.default.today', from: 'filters.default.yearStart', to: 'filters.default.sameAsOf' },
};

/** The filter form: applying it writes the filters into the URL (shareable, Back works). */
function FilterForm({
  code,
  path,
  fields,
  filters,
  options,
  entity,
  onEntity,
  onUnit,
  onUnitGone,
}: {
  code: ReportCode;
  path: string;
  fields: readonly FilterField[];
  filters: ReportFilters;
  options: FormOptions;
  /** The entity whose departments `options.units` are: chosen here, or outside the form (payroll). */
  entity: string | undefined;
  onEntity: (entity: string | undefined) => void;
  onUnit: () => void;
  /** The chosen department is not one of the entity's; `applied`: the URL itself holds that pair. */
  onUnitGone: (applied: boolean) => void;
}) {
  const { t } = useReportsTranslation();
  const [values, setValues] = useState<FormValues>(() => formValues(filters));
  const [errors, setErrors] = useState<FormValues>({});
  // Values set outside this form (the payroll run picker) survive Apply and Clear. A field of this form is
  // never a key here, not even as undefined: spread after the form's values, it would wipe the choice.
  const kept: ReportFilters = {
    run_id: filters.run_id,
    ...(fields.includes('legal_entity_id') ? {} : { legal_entity_id: filters.legal_entity_id }),
  };
  const unit = values.org_unit_id;
  const unitGone = !!entity && !!unit && options.status === 'ready' && !options.units.some((item) => item.id === unit);
  const applied = entity === filters.legal_entity_id && unit === filters.org_unit_id;
  useEffect(() => {
    if (!unitGone) return;
    setValues((current) => ({ ...current, org_unit_id: '' }));
    onUnitGone(applied);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- once per department that is gone
  }, [unitGone]);
  const set = (field: FilterField) => (event: { target: { value: string } }) => setValues((current) => ({ ...current, [field]: event.target.value }));

  function submit(event: FormEvent) {
    event.preventDefault();
    const outcome = validateFilters(values);
    if (!outcome.ok) {
      setErrors(outcome.errors);
      return;
    }
    setErrors({});
    navigate(`${path}${filtersQuery({ ...outcome.filters, ...kept })}`);
  }

  return (
    <form onSubmit={submit} noValidate aria-label={t('filters.label')} className="mb-6 flex flex-wrap items-end gap-3 print:hidden">
      {DATE_FIELDS.filter(({ field }) => fields.includes(field)).map(({ field, label }) => (
        <Field key={field} label={t(label)} hint={t(DEFAULT_HINTS[code]?.[field] ?? 'filters.defaultHint')} error={errors[field] ? t(errors[field]) : undefined} className="w-44">
          {(control) => <Input {...control} type="date" value={values[field] ?? ''} onChange={set(field)} />}
        </Field>
      ))}
      {fields.includes('within_days') ? (
        <Field label={t('filters.withinDays')} hint={t('filters.withinHint')} error={errors.within_days ? t(errors.within_days) : undefined} className="w-44">
          {(control) => <Input {...control} type="number" inputMode="numeric" min={1} max={365} value={values.within_days ?? ''} onChange={set('within_days')} />}
        </Field>
      ) : null}
      {fields.includes('legal_entity_id') ? (
        <Field label={t('filters.entity')} className="w-56">
          {(control) => (
            <Select
              {...control}
              value={values.legal_entity_id ?? ''}
              onChange={(event) => {
                set('legal_entity_id')(event);
                onEntity(event.target.value || undefined);
              }}
            >
              <option value="">{t('filters.allEntities')}</option>
              {options.entities.map((item) => (
                <option key={item.id} value={item.id}>{item.name}</option>
              ))}
            </Select>
          )}
        </Field>
      ) : null}
      {fields.includes('org_unit_id') ? (
        <Field label={t('filters.unit')} hint={entity && options.status === 'failed' ? t('filters.unitsFailed') : undefined} className="w-56">
          {(control) => (
            <Select
              {...control}
              value={unit ?? ''}
              disabled={options.status === 'loading'}
              onChange={(event) => {
                set('org_unit_id')(event);
                onUnit();
              }}
            >
              <option value="">{t('filters.allUnits')}</option>
              {options.units.map((item) => (
                <option key={item.id} value={item.id}>{item.name}</option>
              ))}
            </Select>
          )}
        </Field>
      ) : null}
      <div className="flex gap-2">
        <Button type="submit">{t('filters.apply')}</Button>
        <Button type="button" variant="ghost" onClick={() => navigate(`${path}${filtersQuery(kept)}`)}>
          {t('filters.reset')}
        </Button>
      </div>
    </form>
  );
}

// --- export + print ------------------------------------------------------------------------------

/** "Export Excel": downloads the workbook the server builds (same filters as the screen). */
function ExportButton({ code, run, disabled }: { code: ReportCode; run: (() => Promise<ClientResult<Blob>>) | null; disabled: boolean }) {
  const { t } = useReportsTranslation();
  const today = useTodayCivilDate();
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function download() {
    if (!run) return;
    setBusy(true);
    setFailure(null);
    const outcome = await callApi(run);
    setBusy(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    saveBlob(`${reportSlug(code)}-${today}.xlsx`, outcome.data);
  }

  return (
    <div className="flex flex-col items-end gap-2">
      <Button type="button" onClick={() => void download()} disabled={disabled || busy || !run} aria-busy={busy || undefined}>
        <DownloadIcon aria-hidden="true" />
        {busy ? t('actions.exporting') : t('actions.export')}
      </Button>
      {failure ? <SaveFailureMessage failure={failure} /> : null}
    </div>
  );
}

// --- the report frame ----------------------------------------------------------------------------

export interface ReportScreenProps<T> {
  code: ReportCode;
  fields: readonly FilterField[];
  /** `null` while the report cannot be asked for yet (payroll: no run picked). */
  load: ((client: ApiClient, filters: ReportFilters) => Promise<ClientResult<T>>) | null;
  exportXlsx: ((client: ApiClient, filters: ReportFilters) => Promise<ClientResult<Blob>>) | null;
  isEmpty: (data: T) => boolean;
  children: (data: T, filters: ReportFilters) => ReactNode;
  /** Above the report, under the filters (the payroll run picker). */
  before?: ReactNode;
  /** Shown instead of the report when `load` is null. */
  waiting?: ReactNode;
}

/**
 * Every report page: back link, title + one line, Print + Export Excel, filters (in the URL), then
 * loading / error / denied / empty / the report. The filters come from the URL, so a page is
 * shareable and Back / Forward step through filter changes.
 */
export function ReportScreen<T>({ code, fields, load, exportXlsx, isEmpty, children, before, waiting }: ReportScreenProps<T>) {
  const { t } = useReportsTranslation();
  const client = useApiClient();
  const search = useLocationSearch();
  const filters = useMemo(() => readFilters(search), [search]);
  const path = REPORT_PATHS.report(code);
  // Kept here, not in the form: the form starts again on every change of the URL, the lists do not.
  // `entity` is the one chosen in the form, applied or not; `unitRemoved` the URL its message belongs to.
  const [chosen, setChosen] = useState({ search, entity: filters.legal_entity_id });
  const [unitRemoved, setUnitRemoved] = useState<string | null>(null);
  if (chosen.search !== search) {
    setChosen({ search, entity: filters.legal_entity_id });
    if (unitRemoved !== search) setUnitRemoved(null);
  }
  const entities = useEntityOptions();
  const options = { ...useUnitOptions(chosen.entity), entities };

  function unitGone(applied: boolean) {
    if (!applied) {
      setUnitRemoved(search);
      return;
    }
    // The report on the page is asked with this department too: take it out of the URL.
    const next = filtersQuery({ ...filters, org_unit_id: undefined });
    setUnitRemoved(next);
    navigate(`${path}${next}`, { replace: true });
  }

  return (
    <>
      <p className="mb-2 text-sm print:hidden">
        <Link href={REPORT_PATHS.catalog} className="text-primary underline-offset-4 hover:underline">
          {t('allReports')}
        </Link>
      </p>
      <PageHeader
        title={t(`report.${code}.name`)}
        subtitle={t(`report.${code}.line`)}
        actions={
          <div className="flex flex-wrap items-start gap-2 print:hidden">
            <Button type="button" variant="outline" onClick={() => window.print()}>
              <PrinterIcon aria-hidden="true" />
              {t('actions.print')}
            </Button>
            <ExportButton
              key={search}
              code={code}
              run={exportXlsx && load ? () => exportXlsx(client, filters) : null}
              disabled={!load}
            />
          </div>
        }
      />
      {/* Siblings with the same key are not told apart: the old form would stay on the page. */}
      <FilterForm
        key={`form${search}`}
        code={code}
        path={path}
        fields={fields}
        filters={filters}
        options={options}
        entity={chosen.entity}
        onEntity={(entity) => {
          setChosen({ search, entity });
          setUnitRemoved(null);
        }}
        onUnit={() => setUnitRemoved(null)}
        onUnitGone={unitGone}
      />
      <div role="status" className="print:hidden">
        {unitRemoved === search ? <InlineMessage className="mb-6">{t('filters.unitRemoved')}</InlineMessage> : null}
      </div>
      {before}
      {load ? (
        <ReportBody key={`body${search}`} load={() => load(client, filters)} isEmpty={isEmpty}>
          {(data) => children(data, filters)}
        </ReportBody>
      ) : (
        waiting
      )}
    </>
  );
}

function ReportBody<T>({
  load,
  isEmpty,
  children,
}: {
  load: () => Promise<ClientResult<T>>;
  isEmpty: (data: T) => boolean;
  children: (data: T) => ReactNode;
}) {
  const { t } = useReportsTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(load, [client]);
  if (state.status === 'loading') return <LoadingState lines={8} />;
  if (state.status === 'failed') {
    if (state.failure.code === 'VALIDATION_FAILED') {
      return (
        <InlineMessage tone="warning" role="alert">
          {t('filters.rejected')}
        </InlineMessage>
      );
    }
    return <ApiFailureState failure={state.failure} onRetry={reload} />;
  }
  if (isEmpty(state.data)) return <EmptyState icon={TableIcon} title={t('emptyTitle')} description={t('empty')} />;
  return <>{children(state.data)}</>;
}

/** "Period 1 Dec 2026 to 31 Dec 2026" / "As of …" under the filters. */
export function ReportMeta({ children }: { children: ReactNode }) {
  return (
    <p className="mb-4 text-sm text-muted-foreground">
      {children}
    </p>
  );
}
