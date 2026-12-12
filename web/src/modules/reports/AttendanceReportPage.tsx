import { InlineMessage } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { type AttendanceReport, reportsApi } from './reportsApi';
import { formatMinutes } from './reportsModel';
import { DepartmentCell, EmployeeCell, ReportMeta, ReportScreen, ReportSection, ReportTable, Tiles, numClasses, thClasses } from './reportsUi';
import { useReportsTranslation } from './useReportsTranslation';

const COLUMNS = [
  ['present', 'present_days'],
  ['absent', 'absent_days'],
  ['lateDays', 'late_days'],
  ['lateMinutes', 'late_minutes'],
  ['earlyMinutes', 'early_leave_minutes'],
  ['missingPunch', 'missing_punch_days'],
  ['leave', 'leave_days'],
] as const;

/** `/reports/attendance` — per employee totals of a period (at most 62 days; default this month up to yesterday). */
export function AttendanceReportPage() {
  return (
    <ReportScreen<AttendanceReport>
      code="ATTENDANCE"
      fields={['from', 'to', 'legal_entity_id', 'org_unit_id']}
      load={reportsApi.attendance}
      exportXlsx={reportsApi.attendanceXlsx}
      isEmpty={(data) => data.items.length === 0}
    >
      {(data) => <Attendance data={data} />}
    </ReportScreen>
  );
}

function Attendance({ data }: { data: AttendanceReport }) {
  const { t } = useReportsTranslation();
  const dates = useDateFormatters();
  const { totals } = data;
  return (
    <>
      <ReportMeta>
        {t('period', { from: dates.civil(data.from), to: dates.civil(data.to) })}
        {data.computed_to ? ` · ${t('attendance.computedTo', { date: dates.civil(data.computed_to) })}` : null}
      </ReportMeta>
      {data.computed_to ? null : (
        <InlineMessage tone="info" role="status" className="mb-4">
          {t('attendance.notComputed')}
        </InlineMessage>
      )}
      <Tiles
        label={t('report.ATTENDANCE.name')}
        tiles={[
          { key: 'employees', label: t('col.employee'), value: t('count.employees', { count: data.items.length }) },
          { key: 'scheduled', label: t('attendance.scheduled'), value: totals.scheduled_days },
          { key: 'absent', label: t('attendance.absent'), value: totals.absent_days },
          { key: 'late', label: t('attendance.lateMinutes'), value: totals.late_minutes },
        ]}
      />
      <ReportSection title={t('attendance.table')}>
        <ReportTable
          caption={t('attendance.table')}
          head={
            <tr>
              <th scope="col" className={thClasses}>{t('col.employee')}</th>
              <th scope="col" className={thClasses}>{t('col.department')}</th>
              {COLUMNS.map(([label]) => (
                <th key={label} scope="col" className={`${thClasses} text-end`}>{t(`attendance.${label}`)}</th>
              ))}
              <th scope="col" className={`${thClasses} text-end`}>{t('attendance.worked')}</th>
            </tr>
          }
        >
          {data.items.map((row) => (
            <tr key={row.employee.id} className="border-t border-border">
              <EmployeeCell employee={row.employee} />
              <DepartmentCell employee={row.employee} />
              {COLUMNS.map(([label, field]) => (
                <td key={label} className={`${numClasses} ${field === 'absent_days' && row.totals.absent_days > 0 ? 'font-semibold text-warning-fg' : ''}`}>
                  {row.totals[field]}
                </td>
              ))}
              <td className={numClasses}>
                <bdi dir="ltr">{formatMinutes(row.totals.worked_minutes)}</bdi>
              </td>
            </tr>
          ))}
        </ReportTable>
      </ReportSection>
    </>
  );
}
