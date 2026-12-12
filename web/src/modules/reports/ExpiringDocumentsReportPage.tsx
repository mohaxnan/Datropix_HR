import { useDateFormatters } from '@/lib/date';
import { type ExpiringDocumentsReport, reportsApi } from './reportsApi';
import { DepartmentCell, EmployeeCell, ReportMeta, ReportScreen, ReportSection, ReportTable, Tiles, tdClasses, thClasses } from './reportsUi';
import { useReportsTranslation } from './useReportsTranslation';

/** `/reports/expiring-documents?within=90` — expired documents and the ones (and contracts) ending within N days. */
export function ExpiringDocumentsReportPage() {
  return (
    <ReportScreen<ExpiringDocumentsReport>
      code="EXPIRING_DOCUMENTS"
      fields={['within_days', 'legal_entity_id', 'org_unit_id']}
      load={reportsApi.expiringDocuments}
      exportXlsx={reportsApi.expiringDocumentsXlsx}
      isEmpty={(data) => data.documents.length === 0 && data.contracts.length === 0}
    >
      {(data) => <Documents data={data} />}
    </ReportScreen>
  );
}

/** "Expired 3 days ago" / "Expires today" / "In 12 days" — words, never colour alone. */
function DaysLeft({ days }: { days: number }) {
  const { t } = useReportsTranslation();
  if (days === 0) return <span className="font-semibold text-warning-fg">{t('documents.today')}</span>;
  if (days < 0) {
    return <span className="font-semibold text-danger-fg">{t('documents.expiredAgo', { days: t('count.days', { count: -days }) })}</span>;
  }
  return <span>{t('documents.expiresIn', { days: t('count.days', { count: days }) })}</span>;
}

function Documents({ data }: { data: ExpiringDocumentsReport }) {
  const { t } = useReportsTranslation();
  const dates = useDateFormatters();
  return (
    <>
      <ReportMeta>{t('documents.within', { days: t('count.days', { count: data.within_days }), date: dates.civil(data.as_of) })}</ReportMeta>
      <Tiles
        label={t('report.EXPIRING_DOCUMENTS.name')}
        tiles={[
          { key: 'documents', label: t('documents.documents'), value: data.documents.length },
          { key: 'expired', label: t('documents.expired'), value: data.expired_count },
          { key: 'contracts', label: t('documents.contracts'), value: data.contracts.length },
        ]}
      />
      {data.documents.length > 0 ? (
        <ReportSection title={t('documents.documentsTable')}>
          <ReportTable
            caption={t('documents.documentsTable')}
            head={
              <tr>
                <th scope="col" className={thClasses}>{t('col.employee')}</th>
                <th scope="col" className={thClasses}>{t('col.department')}</th>
                <th scope="col" className={thClasses}>{t('documents.type')}</th>
                <th scope="col" className={thClasses}>{t('documents.expiry')}</th>
                <th scope="col" className={thClasses}>{t('documents.left')}</th>
              </tr>
            }
          >
            {data.documents.map((row) => (
              <tr key={row.document_id} className="border-t border-border">
                <EmployeeCell employee={row.employee} />
                <DepartmentCell employee={row.employee} />
                <td className={tdClasses}>{t(`documents.typeName.${row.document_type}`)}</td>
                <td className={tdClasses}>{dates.recorded(row.expiry_date)}</td>
                <td className={tdClasses}><DaysLeft days={row.days_left} /></td>
              </tr>
            ))}
          </ReportTable>
        </ReportSection>
      ) : null}
      {data.contracts.length > 0 ? (
        <ReportSection title={t('documents.contractsTable')}>
          <ReportTable
            caption={t('documents.contractsTable')}
            head={
              <tr>
                <th scope="col" className={thClasses}>{t('col.employee')}</th>
                <th scope="col" className={thClasses}>{t('col.department')}</th>
                <th scope="col" className={thClasses}>{t('documents.kind')}</th>
                <th scope="col" className={thClasses}>{t('documents.date')}</th>
                <th scope="col" className={thClasses}>{t('documents.left')}</th>
              </tr>
            }
          >
            {data.contracts.map((row) => (
              <tr key={`${row.contract_id}-${row.kind}`} className="border-t border-border">
                <EmployeeCell employee={row.employee} />
                <DepartmentCell employee={row.employee} />
                <td className={tdClasses}>{t(`documents.kindName.${row.kind}`)}</td>
                <td className={tdClasses}>{dates.civil(row.date)}</td>
                <td className={tdClasses}><DaysLeft days={row.days_left} /></td>
              </tr>
            ))}
          </ReportTable>
        </ReportSection>
      ) : null}
    </>
  );
}
