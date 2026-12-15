import { BanknoteIcon } from 'lucide-react';
import { useMemo } from 'react';
import { navigate, useLocationSearch } from '@/app/router';
import { EmptyState } from '@/components/states';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { REPORT_PATHS } from './paths';
import { type PayrollReport, type ReportFilters, reportsApi } from './reportsApi';
import { filtersQuery, formatSar, readFilters } from './reportsModel';
import {
  BarChart,
  DepartmentCell,
  EmployeeCell,
  ReportMeta,
  ReportScreen,
  ReportSection,
  ReportTable,
  Sar,
  Tiles,
  numClasses,
  tdClasses,
  thClasses,
  useFilterOptions,
  usePickName,
} from './reportsUi';
import { useLineLabel } from '@/modules/payroll/payrollUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { useReportsTranslation } from './useReportsTranslation';

const PATH = REPORT_PATHS.report('PAYROLL');

/** `/reports/payroll?entity=…&run=…` — one monthly run: totals, net by department, by pay item, per employee. */
export function PayrollReportPage() {
  const { t } = useReportsTranslation();
  const search = useLocationSearch();
  const filters = useMemo(() => readFilters(search), [search]);
  const runId = filters.run_id;
  return (
    <ReportScreen<PayrollReport>
      code="PAYROLL"
      fields={['org_unit_id']}
      load={runId ? (client, f) => reportsApi.payroll(client, { ...f, run_id: runId }) : null}
      exportXlsx={runId ? (client, f) => reportsApi.payrollXlsx(client, { ...f, run_id: runId }) : null}
      isEmpty={(data) => data.items.length === 0}
      before={<RunPicker filters={filters} />}
      waiting={<EmptyState icon={BanknoteIcon} title={t('payroll.pickTitle')} description={t('payroll.pick')} />}
    >
      {(data) => <Payroll data={data} />}
    </ReportScreen>
  );
}

/** Entity, then the month's run; both kept in the URL (`entity`, `run`), the department filter is kept too. */
function RunPicker({ filters }: { filters: ReportFilters }) {
  const { t } = useReportsTranslation();
  const monthLabel = useMonthLabel();
  const client = useApiClient();
  const options = useFilterOptions();
  const entity = filters.legal_entity_id;
  const runs = useApiLoad(() => reportsApi.runs(client, entity), [client, entity]);
  const entityName = (id: string) => options.entities.find((item) => item.id === id)?.name ?? '';
  const go = (next: ReportFilters) => navigate(`${PATH}${filtersQuery({ org_unit_id: filters.org_unit_id, ...next })}`);
  const list = runs.state.status === 'ready' ? runs.state.data.items : [];

  return (
    <div className="mb-6 flex flex-wrap items-end gap-3 print:hidden">
      <Field label={t('filters.entity')} className="w-56">
        {(control) => (
          <Select {...control} value={entity ?? ''} onChange={(event) => go({ legal_entity_id: event.target.value || undefined })}>
            <option value="">{t('filters.allEntities')}</option>
            {options.entities.map((item) => (
              <option key={item.id} value={item.id}>{item.name}</option>
            ))}
          </Select>
        )}
      </Field>
      <Field label={t('payroll.run')} className="w-72">
        {(control) => (
          <Select
            {...control}
            value={filters.run_id ?? ''}
            disabled={runs.state.status !== 'ready' || list.length === 0}
            onChange={(event) => go({ legal_entity_id: entity, run_id: event.target.value || undefined })}
          >
            <option value="">{t('payroll.pickRun')}</option>
            {list.map((run) => (
              <option key={run.id} value={run.id}>
                {[monthLabel(run.month), entity ? null : entityName(run.legal_entity_id), t(`payroll.status.${run.status}`)].filter(Boolean).join(' · ')}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {runs.state.status === 'failed' ? (
        <InlineMessage tone="danger" role="alert">{t('payroll.runsFailed')}</InlineMessage>
      ) : null}
      {runs.state.status === 'ready' && list.length === 0 ? (
        <p className="text-sm text-muted-foreground" role="status">{t('payroll.noRuns')}</p>
      ) : null}
    </div>
  );
}

const MONEY_COLUMNS = [
  ['gross', 'gross'],
  ['deductions', 'deductions'],
  ['gosiEmployee', 'gosi_employee'],
  ['net', 'net'],
  ['gosiEmployer', 'gosi_employer'],
] as const;

function Payroll({ data }: { data: PayrollReport }) {
  const { t } = useReportsTranslation();
  const monthLabel = useMonthLabel();
  const pick = usePickName();
  // Pay item names: ours for the system's codes (T-0167), the company's own from the report (T-0168).
  const lineLabel = useLineLabel(
    data.by_component.flatMap(({ code, name_ar, name_en }) => (name_ar && name_en ? [{ code, name_ar, name_en }] : [])),
  );
  // Two codes may carry one name: those rows add the code, so they can be told apart.
  const nameCount = new Map<string, Set<string>>();
  for (const { code } of data.by_component) nameCount.set(lineLabel(code), (nameCount.get(lineLabel(code)) ?? new Set()).add(code));
  const sameName = (code: string) => (nameCount.get(lineLabel(code))?.size ?? 0) > 1;
  const { totals } = data;
  const provisional = data.status !== 'APPROVED' && data.status !== 'LOCKED';
  return (
    <>
      <ReportMeta>
        {pick(data.legal_entity_name_ar, data.legal_entity_name_en)} · {monthLabel(data.month)} · {t(`payroll.status.${data.status}`)}
      </ReportMeta>
      {provisional ? (
        <InlineMessage tone="warning" role="status" className="mb-4">
          {t('payroll.provisional')}
        </InlineMessage>
      ) : null}
      <Tiles
        label={t('report.PAYROLL.name')}
        tiles={[
          { key: 'employees', label: t('payroll.employees'), value: totals.employee_count },
          { key: 'gross', label: t('payroll.gross'), value: <Sar halalas={totals.gross} /> },
          { key: 'deductions', label: t('payroll.deductions'), value: <Sar halalas={totals.deductions} /> },
          { key: 'net', label: t('payroll.net'), value: <Sar halalas={totals.net} /> },
          { key: 'gosiEmployee', label: t('payroll.gosiEmployee'), value: <Sar halalas={totals.gosi_employee} /> },
          { key: 'gosiEmployer', label: t('payroll.gosiEmployer'), value: <Sar halalas={totals.gosi_employer} /> },
        ]}
      />
      {data.by_org_unit.length > 0 ? (
        <ReportSection title={t('payroll.byUnit')}>
          <BarChart
            label={t('payroll.byUnit')}
            bars={data.by_org_unit.map((unit, index) => ({
              id: unit.org_unit_id ?? `none-${index}`,
              label: pick(unit.name_ar, unit.name_en) ?? t('unassigned'),
              value: unit.amounts.net,
              display: `${formatSar(unit.amounts.net)} ${t('sar')}`,
            }))}
          />
        </ReportSection>
      ) : null}
      {data.by_component.length > 0 ? (
        <ReportSection title={t('payroll.byComponent')}>
          <ReportTable
            caption={t('payroll.byComponent')}
            head={
              <tr>
                <th scope="col" className={thClasses}>{t('payroll.component')}</th>
                <th scope="col" className={thClasses}>{t('payroll.kind')}</th>
                <th scope="col" className={`${thClasses} text-end`}>{t('payroll.employees')}</th>
                <th scope="col" className={`${thClasses} text-end`}>{t('payroll.amount')}</th>
              </tr>
            }
          >
            {data.by_component.map((component) => (
              <tr key={`${component.kind}-${component.code}`} className="border-t border-border">
                <th scope="row" className={`${tdClasses} font-normal`}>
                  {lineLabel(component.code)}
                  {sameName(component.code) ? <> (<bdi dir="ltr" className="font-mono">{component.code}</bdi>)</> : null}
                </th>
                <td className={tdClasses}>{t(`payroll.kindName.${component.kind}`)}</td>
                <td className={numClasses}>{component.employee_count}</td>
                <td className={numClasses}><Sar halalas={component.amount} unit={false} /></td>
              </tr>
            ))}
          </ReportTable>
        </ReportSection>
      ) : null}
      <ReportSection title={t('payroll.table')}>
        <ReportTable
          caption={t('payroll.table')}
          head={
            <tr>
              <th scope="col" className={thClasses}>{t('col.employee')}</th>
              <th scope="col" className={thClasses}>{t('col.department')}</th>
              {MONEY_COLUMNS.map(([label]) => (
                <th key={label} scope="col" className={`${thClasses} text-end`}>{t(`payroll.${label}`)}</th>
              ))}
            </tr>
          }
        >
          {data.items.map((row) => (
            <tr key={row.employee.id} className="border-t border-border">
              <EmployeeCell employee={row.employee} />
              <DepartmentCell employee={row.employee} />
              {MONEY_COLUMNS.map(([label, field]) => (
                <td key={label} className={`${numClasses} ${field === 'net' ? 'font-semibold' : ''}`}>
                  <Sar halalas={row[field]} unit={false} />
                </td>
              ))}
            </tr>
          ))}
        </ReportTable>
      </ReportSection>
    </>
  );
}
