import { useDateFormatters } from '@/lib/date';
import { type HeadcountReport, reportsApi } from './reportsApi';
import { formatX100 } from './reportsModel';
import {
  BarChart,
  GroupTable,
  ReportMeta,
  ReportScreen,
  ReportSection,
  ReportTable,
  Tiles,
  numClasses,
  thClasses,
  usePickName,
} from './reportsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { useReportsTranslation } from './useReportsTranslation';

/** `/reports/headcount` — employees on a day by department / entity / nationality / gender / title + monthly movement. */
export function HeadcountReportPage() {
  return (
    <ReportScreen<HeadcountReport>
      code="HEADCOUNT"
      fields={['as_of', 'from', 'to', 'legal_entity_id', 'org_unit_id']}
      load={reportsApi.headcount}
      exportXlsx={reportsApi.headcountXlsx}
      isEmpty={(data) => data.total === 0 && data.movement.every((month) => month.hires === 0 && month.leavers === 0)}
    >
      {(data) => <Headcount data={data} />}
    </ReportScreen>
  );
}

function Headcount({ data }: { data: HeadcountReport }) {
  const { t } = useReportsTranslation();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const pick = usePickName();
  return (
    <>
      <ReportMeta>
        {t('asOf', { date: dates.civil(data.as_of) })} · {t('period', { from: dates.civil(data.from), to: dates.civil(data.to) })}
      </ReportMeta>
      <Tiles
        label={t('report.HEADCOUNT.name')}
        tiles={[
          { key: 'total', label: t('headcount.total'), value: data.total },
          { key: 'saudi', label: t('headcount.saudi'), value: data.saudi_count },
          { key: 'nonSaudi', label: t('headcount.nonSaudi'), value: data.non_saudi_count },
          { key: 'share', label: t('headcount.saudiShare'), value: <bdi dir="ltr">{formatX100(data.saudi_share_bp)}%</bdi> },
        ]}
      />
      {data.by_org_unit.length > 0 ? (
        <ReportSection title={t('headcount.byUnit')}>
          <BarChart
            label={t('headcount.byUnit')}
            bars={data.by_org_unit.map((group, index) => ({
              id: group.key ?? `none-${index}`,
              label: pick(group.name_ar, group.name_en) ?? t('unassigned'),
              value: group.count,
              display: String(group.count),
            }))}
          />
        </ReportSection>
      ) : null}
      <div className="grid gap-x-6 md:grid-cols-2">
        <ReportSection title={t('headcount.byEntity')}>
          <GroupTable caption={t('headcount.byEntity')} groups={data.by_legal_entity} />
        </ReportSection>
        <ReportSection title={t('headcount.byNationality')}>
          <GroupTable caption={t('headcount.byNationality')} groups={data.by_nationality_group} />
        </ReportSection>
        <ReportSection title={t('headcount.byGender')}>
          <GroupTable caption={t('headcount.byGender')} groups={data.by_gender} />
        </ReportSection>
        <ReportSection title={t('headcount.byPosition')}>
          <GroupTable caption={t('headcount.byPosition')} groups={data.by_position} />
        </ReportSection>
      </div>
      <ReportSection title={t('headcount.movement')}>
        <ReportTable
          caption={t('headcount.movement')}
          head={
            <tr>
              <th scope="col" className={thClasses}>{t('headcount.month')}</th>
              <th scope="col" className={`${thClasses} text-end`}>{t('headcount.hires')}</th>
              <th scope="col" className={`${thClasses} text-end`}>{t('headcount.leavers')}</th>
              <th scope="col" className={`${thClasses} text-end`}>{t('headcount.end')}</th>
            </tr>
          }
        >
          {data.movement.map((month) => (
            <tr key={month.month} className="border-t border-border">
              <th scope="row" className={`${thClasses} font-normal`}>
                {monthLabel(month.month)}
              </th>
              <td className={numClasses}>{month.hires}</td>
              <td className={numClasses}>{month.leavers}</td>
              <td className={numClasses}>{month.headcount_end}</td>
            </tr>
          ))}
        </ReportTable>
      </ReportSection>
    </>
  );
}
