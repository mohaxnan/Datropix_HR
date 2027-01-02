import { useDateFormatters } from '@/lib/date';
import { type LoansReport, reportsApi } from './reportsApi';
import { DepartmentCell, EmployeeCell, ReportMeta, ReportScreen, ReportSection, ReportTable, Sar, Tiles, numClasses, tdClasses, thClasses } from './reportsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useReportsTranslation } from './useReportsTranslation';

/** `/reports/loans` — loans and advances not yet repaid. */
export function LoansReportPage() {
  return (
    <ReportScreen<LoansReport>
      code="LOANS"
      fields={['legal_entity_id', 'org_unit_id']}
      load={reportsApi.loans}
      exportXlsx={reportsApi.loansXlsx}
      isEmpty={(data) => data.items.length === 0}
    >
      {(data) => <Loans data={data} />}
    </ReportScreen>
  );
}

function ToPayOutCell({ halalas }: { halalas?: number | null }) {
  return <td className={numClasses}>{halalas == null ? '—' : <Sar halalas={halalas} unit={false} />}</td>;
}

function Loans({ data }: { data: LoansReport }) {
  const { t } = useReportsTranslation();
  const dates = useDateFormatters();
  const pick = usePick();
  const monthLabel = useMonthLabel();
  // Approved loans not paid out yet: their own column, only when the server counts them apart (T-0193).
  const unpaid = data.awaiting_payout_total ?? null;
  // The company forgave a part while a payroll run still deducts the rest: beside what was repaid, never in it (T-0279 S4).
  const anyForgiven = data.items.some(({ forgiven }) => forgiven);
  return (
    <>
      <ReportMeta>{t('asOf', { date: dates.civil(data.as_of) })}</ReportMeta>
      <Tiles
        label={t('report.LOANS.name')}
        tiles={[
          { key: 'outstanding', label: t('loans.outstanding'), value: <Sar halalas={data.outstanding_total} /> },
          ...(unpaid === null ? [] : [{ key: 'toPayOut', label: t('loans.toPayOut'), value: <Sar halalas={unpaid} /> }]),
          { key: 'loans', label: t('loans.loans'), value: data.loan_count },
          { key: 'employees', label: t('loans.employees'), value: data.employee_count },
        ]}
      />
      {data.by_kind.length > 0 ? (
        <ReportSection title={t('loans.byKind')}>
          <ReportTable
            caption={t('loans.byKind')}
            head={
              <tr>
                <th scope="col" className={thClasses}>{t('loans.kind')}</th>
                <th scope="col" className={`${thClasses} text-end`}>{t('loans.loans')}</th>
                <th scope="col" className={`${thClasses} text-end`}>{t('loans.principal')}</th>
                <th scope="col" className={`${thClasses} text-end`}>{t('loans.outstanding')}</th>
                {unpaid === null ? null : <th scope="col" className={`${thClasses} text-end`}>{t('loans.toPayOut')}</th>}
              </tr>
            }
          >
            {data.by_kind.map((kind) => (
              <tr key={kind.kind} className="border-t border-border">
                <th scope="row" className={`${tdClasses} font-normal`}>{t(`loans.kindName.${kind.kind}`)}</th>
                <td className={numClasses}>{kind.loan_count}</td>
                <td className={numClasses}><Sar halalas={kind.principal} unit={false} /></td>
                <td className={numClasses}><Sar halalas={kind.outstanding} unit={false} /></td>
                {unpaid === null ? null : <ToPayOutCell halalas={kind.awaiting_payout} />}
              </tr>
            ))}
          </ReportTable>
        </ReportSection>
      ) : null}
      <ReportSection title={t('loans.table')}>
        <ReportTable
          caption={t('loans.table')}
          head={
            <tr>
              <th scope="col" className={thClasses}>{t('col.employee')}</th>
              <th scope="col" className={thClasses}>{t('col.department')}</th>
              <th scope="col" className={thClasses}>{t('loans.kind')}</th>
              <th scope="col" className={`${thClasses} text-end`}>{t('loans.principal')}</th>
              <th scope="col" className={`${thClasses} text-end`}>{t('loans.repaid')}</th>
              {anyForgiven ? <th scope="col" className={`${thClasses} text-end`}>{t('loans.forgiven')}</th> : null}
              <th scope="col" className={`${thClasses} text-end`}>{t('loans.outstanding')}</th>
              {unpaid === null ? null : <th scope="col" className={`${thClasses} text-end`}>{t('loans.toPayOut')}</th>}
              <th scope="col" className={thClasses}>{t('loans.installments')}</th>
              <th scope="col" className={thClasses}>{t('loans.nextDue')}</th>
            </tr>
          }
        >
          {data.items.map((row) => (
            <tr key={row.loan_id} className="border-t border-border">
              <EmployeeCell employee={row.employee} />
              <DepartmentCell employee={row.employee} />
              <td className={tdClasses}>{row.loan_type ? pick(row.loan_type.name_ar, row.loan_type.name_en) : t(`loans.kindName.${row.kind}`)}</td>
              <td className={numClasses}><Sar halalas={row.principal} unit={false} /></td>
              <td className={numClasses}><Sar halalas={row.repaid} unit={false} /></td>
              {anyForgiven ? <td className={numClasses}><Sar halalas={row.forgiven ?? 0} unit={false} /></td> : null}
              <td className={`${numClasses} font-semibold`}><Sar halalas={row.outstanding} unit={false} /></td>
              {unpaid === null ? null : <ToPayOutCell halalas={row.awaiting_payout} />}
              <td className={tdClasses}>{t('loans.installmentsValue', { open: row.open_installments, total: row.installment_count })}</td>
              <td className={tdClasses}>{row.next_due_month ? monthLabel(row.next_due_month) : t('loans.none')}</td>
            </tr>
          ))}
        </ReportTable>
      </ReportSection>
    </>
  );
}
