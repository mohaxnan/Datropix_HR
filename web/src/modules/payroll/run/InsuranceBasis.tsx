import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { PERMISSION } from '@/lib/permissions';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { useRecordRights } from '../groupRights';
import type { Payslip } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';

/** The sentences about his shares, as the calculation left them (T-0291): why one is missing or smaller, and what they rest on. */
export function insuranceWords({ facts: { gosi_basis: basis, gosi_reduction: reduction }, gosi_regime: regime, social_insurance: shares }: Pick<Payslip, 'facts' | 'gosi_regime' | 'social_insurance'>): string[] {
  const words: string[] = [];
  if (reduction) words.push(reduction);
  // An older payslip does not say why it has no share (q1075-4).
  else if (basis && regime === 'NON_SAUDI' && shares?.employee_share === 0 && (shares.insurable_wage ?? 0) > 0) words.push('noShare');
  // Of somebody who is not Saudi only the registration can be missing.
  if (basis) words.push(basis === 'ASSUMED' && regime === 'NON_SAUDI' ? 'ASSUMED_OTHER' : basis);
  return words;
}

/** For a full month and before the limits: an explanation of the insured wage, not a part of a sum. Nothing when no commission counted. */
export function WageCommission({ halalas }: { halalas: number | null | undefined }) {
  const { t } = usePayrollTranslation();
  return halalas ? (
    <p className="text-sm text-muted-foreground">
      {t('person.insurance.commission')} <Sar halalas={halalas} unit />
    </p>
  ) : null;
}

/** Nothing for a payslip calculated before it was kept. The facts themselves are in his file, for who may read it. */
export function InsuranceBasis({ payslip }: { payslip: Payslip }) {
  const { t } = usePayrollTranslation();
  const { can } = useRecordRights();
  const words = insuranceWords(payslip);
  if (words.length === 0) return null;
  return (
    <div data-insurance-basis="" className="flex flex-col items-start gap-2 text-sm">
      <p className="font-semibold">{t('person.insurance.basis.title')}</p>
      {words.map((key) => (
        <p key={key} className="text-muted-foreground">
          {t(`person.insurance.basis.${key}`)}
        </p>
      ))}
      {can(PERMISSION.employeeRead) ? (
        <Button asChild variant="outline" size="sm" className="max-md:h-11">
          <Link href={PEOPLE_PATHS.employeePay(payslip.employee_id)}>{t('person.insurance.basis.open')}</Link>
        </Button>
      ) : null}
    </div>
  );
}
