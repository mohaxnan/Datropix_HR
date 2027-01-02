import { Link } from '@/app/router';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { PERMISSION } from '@/lib/permissions';
import { TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { nationalityName } from '@/modules/people/nationalities';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { useMonthLabel } from '@/modules/time/timeUi';
import { useRecordRights } from '../../groupRights';
import { Sar } from '../../payrollUi';
import type { InsurancePerson } from '../../payrollTypes';
import { FactRows, PersonHead, SideDrawer } from '../../run/SideDrawer';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { byWeight, percent, registeredOf, sourceOf, toneOf } from './insuranceModel';

const th = 'px-3 py-2 text-start font-semibold';
const td = 'px-3 py-2 text-start tabular-nums';

/** One employee of the list: every remark with what it means, his facts, and what is taken with its branches. It changes nothing: his facts are in his file. */
export function InsurancePersonDrawer({ person, entity, ratesHref, onClose }: { person: InsurancePerson; /** The name of his establishment, when there are several. */ entity: string | null; ratesHref: string | null; onClose: () => void }) {
  const { t, i18n } = usePayrollTranslation();
  const pick = usePick();
  const monthLabel = useMonthLabel();
  const { can } = useRecordRights();
  const { employee, branches, issues, insurable_commission: commission } = person;
  const say = (key: string) => t(`paySettings.insurance.${key}`);
  const money = (halalas: number | null) => (halalas === null ? '—' : <Sar halalas={halalas} unit />);
  return (
    <SideDrawer
      title={say('details.title')}
      onClose={onClose}
      action={
        can(PERMISSION.employeeRead) ? (
          <Button asChild className="max-md:h-11">
            <Link href={PEOPLE_PATHS.employeePay(employee.id)}>{t('person.insurance.basis.open')}</Link>
          </Button>
        ) : null
      }
    >
      <PersonHead name={pick(employee.full_name_ar, employee.full_name_en)} code={employee.employee_code} />
      {/* Before everything it speaks of: the remarks are of today, the figures are not. */}
      {person.from_payslip ? <p className="text-sm text-muted-foreground">{say('details.fromPayslip')}</p> : null}
      {issues.length > 0 ? (
        <section aria-labelledby="insurance-issues" className="flex flex-col gap-2.5">
          <h3 id="insurance-issues" className="font-semibold">
            {say('column.issues')}
          </h3>
          <ul className="flex flex-col gap-3 text-sm">
            {byWeight(issues).map((issue) => (
              <li key={issue} className="flex flex-col items-start gap-1">
                <Badge tone={toneOf(issue)}>{say(`issue.${issue}`)}</Badge>
                <p className="text-muted-foreground">{say(`issueAbout.${issue}`)}</p>
                {issue === 'NO_RATE' && ratesHref ? (
                  <Link href={ratesHref} className="underline underline-offset-4 hover:no-underline">
                    {say('tab.rates')}
                  </Link>
                ) : null}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      <FactRows
        facts={[
          ...(entity ? [{ label: say('details.entity'), value: entity }] : []),
          { label: say('column.nationality'), value: nationalityName(person.nationality, i18n.language.startsWith('ar') ? 'ar' : 'en') },
          { label: say('column.age'), value: person.age ?? '—' },
          { label: say('column.id'), value: person.id_number ? <bdi dir="ltr">{person.id_number}</bdi> : '—' },
          { label: say('filter.registered'), value: say(`registered.${registeredOf(person)}`) },
          ...(person.nationality_group === 'SAUDI' ? [{ label: say('filter.case'), value: say(`case.${person.case ?? 'NOT_RECORDED'}`) }] : []),
        ]}
      />
      <section aria-labelledby="insurance-shares" className="flex flex-col gap-2.5">
        <h3 id="insurance-shares" className="font-semibold">
          {t('paySettings.insurance.details.shares', { month: monthLabel(person.month) })}
        </h3>
        {person.reduction ? <p className="text-sm text-muted-foreground">{person.from_payslip ? say(`reductionThen.${person.reduction}`) : t(`person.insurance.basis.${person.reduction}`)}</p> : null}
        <FactRows
          facts={[
            { label: say('column.source'), value: say(sourceOf(person)) },
            { label: say('column.regime'), value: say(`regime.${person.regime}`) },
            { label: say('filter.basis'), value: say(`basis.${person.basis}`) },
            { label: t('person.insurance.wage'), value: money(person.insurable_wage) },
            { label: t('person.insurance.employee'), value: money(person.employee_share) },
            { label: t('person.insurance.employer'), value: money(person.employer_share) },
          ]}
        />
        {/* For a full month and before the limits: an explanation of the wage, not a part of a sum. */}
        {commission === null ? null : (
          <p className="text-sm text-muted-foreground">
            {say('details.commission')} <Sar halalas={commission} unit />
          </p>
        )}
        <TableRegion label={say('details.rates')}>
          <table className="w-full text-sm">
            <caption className="sr-only">{say('details.rates')}</caption>
            <thead className="bg-table-head">
              <tr>
                <th scope="col" className={th}>{say('details.branch')}</th>
                <th scope="col" className={th}>{say('column.employer')}</th>
                <th scope="col" className={th}>{say('column.employee_rate')}</th>
              </tr>
            </thead>
            <tbody>
              {branches.map((one) => (
                <tr key={one.branch} className="border-t border-border">
                  <th scope="row" className={`${td} font-normal`}>{say(`branch.${one.branch}`)}</th>
                  <td className={td}>{percent(one.employer_rate_bp)}</td>
                  <td className={td}>{percent(one.employee_rate_bp)}</td>
                </tr>
              ))}
              <tr className="border-t border-border font-semibold">
                <th scope="row" className={td}>{say('details.total')}</th>
                <td className={td}>{percent(person.employer_rate_bp)}</td>
                <td className={td}>{percent(person.employee_rate_bp)}</td>
              </tr>
            </tbody>
          </table>
        </TableRegion>
      </section>
    </SideDrawer>
  );
}
