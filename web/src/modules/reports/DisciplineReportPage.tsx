import { useDateFormatters } from '@/lib/date';
import { type DisciplineReport, reportsApi } from './reportsApi';
import {
  DepartmentCell,
  EmployeeCell,
  GroupTable,
  ReportMeta,
  ReportScreen,
  ReportSection,
  ReportTable,
  Sar,
  Tiles,
  numClasses,
  tdClasses,
  thClasses,
  usePickName,
} from './reportsUi';
import { useReportsTranslation } from './useReportsTranslation';

/** `/reports/discipline` — violations recorded in a period, by status / penalty / type and per employee. */
export function DisciplineReportPage() {
  return (
    <ReportScreen<DisciplineReport>
      code="DISCIPLINE"
      fields={['from', 'to', 'legal_entity_id', 'org_unit_id']}
      load={reportsApi.discipline}
      exportXlsx={reportsApi.disciplineXlsx}
      isEmpty={(data) => data.total === 0}
    >
      {(data) => <Discipline data={data} />}
    </ReportScreen>
  );
}

function Discipline({ data }: { data: DisciplineReport }) {
  const { t } = useReportsTranslation();
  const dates = useDateFormatters();
  const pick = usePickName();
  return (
    <>
      <ReportMeta>{t('period', { from: dates.civil(data.from), to: dates.civil(data.to) })}</ReportMeta>
      <Tiles
        label={t('report.DISCIPLINE.name')}
        tiles={[
          { key: 'total', label: t('discipline.total'), value: data.total },
          { key: 'deductions', label: t('discipline.deductions'), value: <Sar halalas={data.approved_deductions} /> },
          { key: 'employees', label: t('col.employee'), value: t('count.employees', { count: data.items.length }) },
        ]}
      />
      <div className="grid gap-x-6 md:grid-cols-2">
        <ReportSection title={t('discipline.byStatus')}>
          <GroupTable caption={t('discipline.byStatus')} groups={data.by_status} />
        </ReportSection>
        <ReportSection title={t('discipline.byPenalty')}>
          <GroupTable caption={t('discipline.byPenalty')} groups={data.by_penalty_kind} />
        </ReportSection>
      </div>
      {data.by_violation_type.length > 0 ? (
        <ReportSection title={t('discipline.byType')}>
          <ReportTable
            caption={t('discipline.byType')}
            head={
              <tr>
                <th scope="col" className={thClasses}>{t('discipline.type')}</th>
                <th scope="col" className={`${thClasses} text-end`}>{t('col.count')}</th>
                <th scope="col" className={`${thClasses} text-end`}>{t('discipline.deductions')}</th>
              </tr>
            }
          >
            {data.by_violation_type.map((type) => (
              <tr key={type.violation_code} className="border-t border-border">
                <th scope="row" className={`${tdClasses} font-normal`}>
                  {pick(type.name_ar, type.name_en) ?? type.violation_code}{' '}
                  <bdi dir="ltr" className="font-mono text-xs text-muted-foreground">{type.violation_code}</bdi>
                </th>
                <td className={numClasses}>{type.count}</td>
                <td className={numClasses}><Sar halalas={type.approved_deductions} unit={false} /></td>
              </tr>
            ))}
          </ReportTable>
        </ReportSection>
      ) : null}
      <ReportSection title={t('discipline.table')}>
        <ReportTable
          caption={t('discipline.table')}
          head={
            <tr>
              <th scope="col" className={thClasses}>{t('col.employee')}</th>
              <th scope="col" className={thClasses}>{t('col.department')}</th>
              <th scope="col" className={`${thClasses} text-end`}>{t('discipline.violations')}</th>
              <th scope="col" className={`${thClasses} text-end`}>{t('discipline.approved')}</th>
              <th scope="col" className={`${thClasses} text-end`}>{t('discipline.pending')}</th>
              <th scope="col" className={`${thClasses} text-end`}>{t('discipline.deductions')}</th>
            </tr>
          }
        >
          {data.items.map((row) => (
            <tr key={row.employee.id} className="border-t border-border">
              <EmployeeCell employee={row.employee} />
              <DepartmentCell employee={row.employee} />
              <td className={numClasses}>{row.violations}</td>
              <td className={numClasses}>{row.approved}</td>
              <td className={numClasses}>{row.pending}</td>
              <td className={numClasses}><Sar halalas={row.approved_deductions} unit={false} /></td>
            </tr>
          ))}
        </ReportTable>
      </ReportSection>
    </>
  );
}
