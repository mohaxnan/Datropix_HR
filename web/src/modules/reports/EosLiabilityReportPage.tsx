import { InlineMessage } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { type EosLiabilityReport, reportsApi } from './reportsApi';
import { DepartmentCell, EmployeeCell, ReportMeta, ReportScreen, ReportSection, ReportTable, Sar, Tiles, X100, numClasses, tdClasses, thClasses } from './reportsUi';
import { useReportsTranslation } from './useReportsTranslation';

/** `/reports/eos-liability` — what end of service would cost on a day, per employee. */
export function EosLiabilityReportPage() {
  return (
    <ReportScreen<EosLiabilityReport>
      code="EOS_LIABILITY"
      fields={['as_of', 'legal_entity_id', 'org_unit_id']}
      load={reportsApi.eosLiability}
      exportXlsx={reportsApi.eosLiabilityXlsx}
      isEmpty={(data) => data.items.length === 0}
    >
      {(data) => <Eos data={data} />}
    </ReportScreen>
  );
}

function Eos({ data }: { data: EosLiabilityReport }) {
  const { t } = useReportsTranslation();
  const dates = useDateFormatters();
  return (
    <>
      <ReportMeta>{t('asOf', { date: dates.civil(data.as_of) })}</ReportMeta>
      {data.rules_need_verification ? (
        <InlineMessage tone="warning" role="status" className="mb-4">
          {t('eos.rulesWarning', { date: dates.civil(data.rules_effective_from) })}
        </InlineMessage>
      ) : null}
      {data.missing_wage_count > 0 ? (
        <InlineMessage tone="warning" role="status" className="mb-4">
          {t('eos.missingWages', { n: data.missing_wage_count })}
        </InlineMessage>
      ) : null}
      <Tiles
        label={t('report.EOS_LIABILITY.name')}
        tiles={[
          { key: 'total', label: t('eos.total'), value: <Sar halalas={data.total} /> },
          { key: 'award', label: t('eos.award'), value: <Sar halalas={data.award_total} /> },
          { key: 'encashment', label: t('eos.encashment'), value: <Sar halalas={data.leave_encashment_total} /> },
          { key: 'employees', label: t('eos.employees'), value: data.items.length },
        ]}
      />
      <ReportSection title={t('eos.table')}>
        <ReportTable
          caption={t('eos.table')}
          head={
            <tr>
              <th scope="col" className={thClasses}>{t('col.employee')}</th>
              <th scope="col" className={thClasses}>{t('col.department')}</th>
              <th scope="col" className={thClasses}>{t('eos.hireDate')}</th>
              <th scope="col" className={thClasses}>{t('eos.service')}</th>
              <th scope="col" className={`${thClasses} text-end`}>{t('eos.wage')}</th>
              <th scope="col" className={`${thClasses} text-end`}>{t('eos.award')}</th>
              <th scope="col" className={`${thClasses} text-end`}>{t('eos.leaveDays')}</th>
              <th scope="col" className={`${thClasses} text-end`}>{t('eos.encashment')}</th>
              <th scope="col" className={`${thClasses} text-end`}>{t('eos.total')}</th>
              <th scope="col" className={thClasses}>{t('eos.notes')}</th>
            </tr>
          }
        >
          {data.items.map((row) => (
            <tr key={row.employee.id} className="border-t border-border">
              <EmployeeCell employee={row.employee} />
              <DepartmentCell employee={row.employee} />
              <td className={tdClasses}>{dates.civil(row.hire_date)}</td>
              <td className={tdClasses}>{t('eos.serviceValue', {
                years: t('eos.serviceYears', { count: row.service.years }),
                months: t('eos.serviceMonths', { count: row.service.months }),
                days: t('eos.serviceDays', { count: row.service.days }),
              })}</td>
              <td className={numClasses}><MaybeSar halalas={row.wage_base} /></td>
              <td className={numClasses}><MaybeSar halalas={row.award} /></td>
              <td className={numClasses}><X100 value={row.leave_days_x100} /></td>
              <td className={numClasses}><MaybeSar halalas={row.leave_encashment} /></td>
              <td className={`${numClasses} font-semibold`}><MaybeSar halalas={row.total} /></td>
              <td className={`${tdClasses} text-warning-fg`}>
                {row.warnings.map((code) => (
                  <span key={code} className="block">{t(`eos.warning.${code}`, { defaultValue: code })}</span>
                ))}
              </td>
            </tr>
          ))}
        </ReportTable>
      </ReportSection>
    </>
  );
}

/** An amount that may be missing (T-0140: no contract on the date): shown as missing, never as 0. */
function MaybeSar({ halalas }: { halalas: number | null }) {
  const { t } = useReportsTranslation();
  if (halalas === null) return <span className="font-normal text-warning-fg">{t('eos.missing')}</span>;
  return <Sar halalas={halalas} unit={false} />;
}
