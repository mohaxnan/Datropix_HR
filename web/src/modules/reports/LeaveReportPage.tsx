import { useDateFormatters } from '@/lib/date';
import { type LeaveReport, reportsApi } from './reportsApi';
import { DepartmentCell, EmployeeCell, ReportMeta, ReportScreen, ReportSection, ReportTable, X100, numClasses, tdClasses, thClasses, usePickName } from './reportsUi';
import { useReportsTranslation } from './useReportsTranslation';

const BALANCE_COLUMNS = [
  ['entitled', 'entitled_x100'],
  ['used', 'used_x100'],
  ['pending', 'pending_x100'],
  ['available', 'available_x100'],
] as const;

/** `/reports/leave` — balances per employee and leave type on a day, and the days taken in the period. */
export function LeaveReportPage() {
  return (
    <ReportScreen<LeaveReport>
      code="LEAVE"
      fields={['as_of', 'from', 'legal_entity_id', 'org_unit_id']}
      load={reportsApi.leave}
      exportXlsx={reportsApi.leaveXlsx}
      isEmpty={(data) => data.items.length === 0}
    >
      {(data) => <Leave data={data} />}
    </ReportScreen>
  );
}

function Leave({ data }: { data: LeaveReport }) {
  const { t } = useReportsTranslation();
  const dates = useDateFormatters();
  const pick = usePickName();
  return (
    <>
      <ReportMeta>
        {t('asOf', { date: dates.civil(data.as_of) })} · {t('period', { from: dates.civil(data.from), to: dates.civil(data.to) })}
      </ReportMeta>
      {data.by_type.length > 0 ? (
        <ReportSection title={t('leave.byType')}>
          <ReportTable
            caption={t('leave.byType')}
            head={
              <tr>
                <th scope="col" className={thClasses}>{t('leave.type')}</th>
                <th scope="col" className={thClasses}>{t('col.employee')}</th>
                <th scope="col" className={`${thClasses} text-end`}>{t('leave.availableDays')}</th>
                <th scope="col" className={`${thClasses} text-end`}>{t('leave.takenDays')}</th>
              </tr>
            }
          >
            {data.by_type.map((type) => (
              <tr key={type.leave_type_code} className="border-t border-border">
                <th scope="row" className={`${tdClasses} font-medium`}>{pick(type.name_ar, type.name_en)}</th>
                <td className={tdClasses}>{t('count.employees', { count: type.employee_count })}</td>
                <td className={numClasses}><X100 value={type.available_x100} /></td>
                <td className={numClasses}>{type.taken_in_period_days}</td>
              </tr>
            ))}
          </ReportTable>
        </ReportSection>
      ) : null}
      <ReportSection title={t('leave.table')}>
        <ReportTable
          caption={t('leave.table')}
          head={
            <tr>
              <th scope="col" className={thClasses}>{t('col.employee')}</th>
              <th scope="col" className={thClasses}>{t('col.department')}</th>
              <th scope="col" className={thClasses}>{t('leave.type')}</th>
              {BALANCE_COLUMNS.map(([label]) => (
                <th key={label} scope="col" className={`${thClasses} text-end`}>{t(`leave.${label}`)}</th>
              ))}
              <th scope="col" className={`${thClasses} text-end`}>{t('leave.taken')}</th>
            </tr>
          }
        >
          {data.items.map((row) => (
            <tr key={`${row.employee.id}-${row.leave_type_code}`} className="border-t border-border">
              <EmployeeCell employee={row.employee} />
              <DepartmentCell employee={row.employee} />
              <td className={tdClasses}>{pick(row.leave_type_name_ar, row.leave_type_name_en)}</td>
              {BALANCE_COLUMNS.map(([label, field]) => (
                <td key={label} className={`${numClasses} ${field === 'available_x100' && row.available_x100 < 0 ? 'font-semibold text-danger-fg' : ''}`}>
                  <X100 value={row[field]} />
                </td>
              ))}
              <td className={numClasses}>{row.taken_in_period_days}</td>
            </tr>
          ))}
        </ReportTable>
      </ReportSection>
    </>
  );
}
