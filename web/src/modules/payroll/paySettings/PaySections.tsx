import { useEffect, useRef } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { DeniedState, LoadingSpinner } from '@/components/states';
import { usePayGroupRoles } from '@/lib/payGroupRoles';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { SettingsSectionPage } from '@/modules/settings/SettingsSectionPage';
import { FinalSettlementTab } from '@/modules/eos/settings/FinalSettlementTab';
import { Folded } from '@/modules/eos/settings/SettingParts';
import { LeaveSettlementTab } from '@/modules/eos/settings/LeaveSettlementTab';
import { EosRulesPage, GosiRatesPage } from '@/modules/settings/SettingsViewPages';
import { type SectionDef, sectionDef } from '@/modules/settings/settingsSections';
import { RolesGate, useGroupRights } from '../groupRights';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { ExemptTab } from './exempt/ExemptTab';
import { ExpensesTab } from './expenses/ExpensesTab';
import { HourPolicies } from './hours/HourPolicies';
import { InsurancePeople } from './insurance/InsurancePeople';
import { AllowancesTab } from './items/AllowancesTab';
import { AttendanceTab } from './items/AttendanceTab';
import { mayReadSettings } from './items/companySettings';
import { LoansTab } from './items/LoansTab';
import { Button } from '@/components/ui/button';
import { SettingsHead } from './SettingsHead';
import { SETUP_STEPS, SetupHead, type SetupStep, setupHref } from './SetupSteps';
import { useSettingsGroup } from './settingsGroup';
import '@/modules/payroll/words/settings';
import '@/modules/payroll/words/work';

// The payroll sections of the settings (`/admin/settings/…`) as pages of the payroll settings (T-0280 S1): the pages of
// before under the head, the names and the places of the approved design.

const INSURANCE_HREF = '/admin/settings/social-insurance';
const COMPONENT_TABS = ['allowances', 'loans', 'additions', 'deductions', 'expenses'] as const;
type ComponentTab = (typeof COMPONENT_TABS)[number];

/**
 * `/admin/settings/pay-components` — what a wage is made of, a tab for each kind of amount; with `&setup=1` the same tabs as the
 * steps of a set-up, without the expenses and with nothing to delete. `?tab=insurance` was the address
 * of the insurance rates before they had a page of their own: it leads there.
 */
export function PayComponentsPage({ def }: { def: SectionDef }) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  const asked = new URLSearchParams(useLocationSearch()).get('tab');
  const { keep, inSetup } = useSettingsGroup();
  const askedStep = useRef<SetupStep | null>(null);
  const mayPay = def.readCodes.some(can);
  const tabs = COMPONENT_TABS.filter((tab) => (tab === 'loans' ? mayReadSettings(can, PERMISSION.loansManage) : mayPay));
  const insurance = asked === 'insurance';
  useEffect(() => {
    if (insurance) navigate(INSURANCE_HREF, { replace: true });
  }, [insurance]);
  const tab: ComponentTab | undefined = tabs.find((one) => one === asked) ?? tabs[0];
  if (insurance) return <LoadingSpinner />;
  const steps = SETUP_STEPS.filter((one) => tabs.includes(one));
  const step = inSetup ? steps.find((one) => one === tab) : undefined;
  const head = step ? (
    <SetupHead steps={steps} step={step} asked={askedStep} />
  ) : (
    <SettingsHead
      title={t('paySettings.menu.components')}
      tab={tab}
      tabs={tabs.map((key) => ({ key, label: t(`paySettings.items.tab.${key}`), href: keep(`/admin/settings/pay-components?tab=${key}`) }))}
      actions={
        mayPay && can(PERMISSION.payrollComponentManage) ? (
          <Button asChild variant="outline" className="max-md:h-11">
            <Link href={setupHref('allowances')}>{t('paySettings.setup.open')}</Link>
          </Button>
        ) : null
      }
    />
  );
  if (tab === 'allowances') return <AllowancesTab head={head} />;
  if (tab === 'loans') return <LoansTab head={head} />;
  if (tab === 'additions' || tab === 'deductions') return <AttendanceTab key={tab} kind={tab === 'additions' ? 'ADDITION' : 'DEDUCTION'} head={head} />;
  return (
    <>
      {head}
      {tab === undefined ? <DeniedState /> : <ExpensesTab />}
    </>
  );
}

/**
 * `/admin/settings/social-insurance` — the rates of the social insurance by version, which every wage pays by law, and in the
 * second tab each employee with what it takes of him (T-0291 S-B). A payroll manager of a pay group sees only its people.
 */
export function SocialInsurancePage({ def }: { def: SectionDef }) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  const { byRole } = useGroupRights();
  const asked = new URLSearchParams(useLocationSearch()).get('tab');
  const mayRates = def.readCodes.some(can);
  const { state } = usePayGroupRoles();
  const mayAll = can(PERMISSION.payrollRunRead);
  const mayPeople = mayAll || byRole;
  // Who asks for the people while his roles are not known yet, or cannot be read, is not refused: the gate says it.
  const tab = !mayRates || (asked === 'people' && (mayPeople || state.status !== 'ready')) ? 'people' : 'rates';
  const people = <InsurancePeople ratesHref={mayRates ? `${INSURANCE_HREF}?tab=rates` : null} />;
  const tabs = mayRates && mayPeople ? (['rates', 'people'] as const).map((key) => ({ key, label: t(`paySettings.insurance.tab.${key}`), href: `${INSURANCE_HREF}?tab=${key}` })) : [];
  return (
    <>
      <SettingsHead title={t('paySettings.menu.insurance')} about={t(tab === 'people' ? 'paySettings.insurance.about' : 'paySettings.insuranceAbout')} first={!mayRates} tabs={tabs} tab={tab} />
      {tab === 'people' ? (
        // For who may also export in the whole company a role adds nothing here; the others are told when theirs cannot be read.
        mayAll && can(PERMISSION.payrollRunExport) ? people : <RolesGate needsRole>{people}</RolesGate>
      ) : (
        <div className="rounded-card border border-border bg-card p-4 md:p-6">
          <GosiRatesPage def={def} framed />
        </div>
      )}
    </>
  );
}

const EOS_TABS = ['eos', 'leave'] as const;

/**
 * `/admin/settings/eos` — what a settlement asks for and the formulas of each pay group, in the second tab what leave pay is counted on
 * (T-0290 W2, W3); under each the company's rules by version, below which nobody is paid.
 */
export function EosSettingsPage({ def }: { def: SectionDef }) {
  const { t } = usePayrollTranslation();
  const tab = new URLSearchParams(useLocationSearch()).get('tab') === 'leave' ? 'leave' : 'eos';
  const { keep } = useSettingsGroup();
  return (
    <>
      <SettingsHead title={t('paySettings.menu.eos')} tab={tab} tabs={EOS_TABS.map((key) => ({ key, label: t(`paySettings.calc.${key}`), href: keep(`/admin/settings/eos?tab=${key}`) }))} />
      <div className="mx-auto flex max-w-175 flex-col gap-4">
        {tab === 'leave' ? <LeaveSettlementTab /> : <FinalSettlementTab />}
        <Folded key={tab} title={t('paySettings.companyRules')}>
          <div>
            <EosRulesPage def={def} framed part={tab} />
          </div>
        </Folded>
      </div>
    </>
  );
}

/** The deductions that attendance brings into a wage are set with the attendance rules: the way there. */
function AttendanceRulesLink() {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  const attendance = sectionDef('ATTENDANCE');
  if (!attendance?.readCodes.some(can)) return null;
  return (
    <section aria-labelledby="pay-attendance-rules" className="mt-7 rounded-card border border-border bg-card px-5 py-4">
      <h2 id="pay-attendance-rules" className="font-semibold">
        {t('paySettings.policies.rules')}
      </h2>
      <p className="mt-1 text-sm text-muted-foreground">{t('paySettings.policies.rulesAbout')}</p>
      <Link href={attendance.href} className="mt-1 inline-flex items-center text-sm underline underline-offset-4 hover:no-underline max-md:min-h-11">
        {t('paySettings.policies.rulesLink')}
      </Link>
    </section>
  );
}

/**
 * `/admin/settings/payroll` — what attendance does to pay: the hour rate policies (T-0285), how an hour is counted without one
 * (with what paying out needs), and in the second tab who is exempt. `?focus=` names a setting of the first one.
 */
export function AttendancePoliciesPage({ def }: { def: SectionDef }) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  const query = new URLSearchParams(useLocationSearch());
  const mayHours = def.readCodes.some(can);
  const mayExempt = can(PERMISSION.timeAttendanceRead);
  const mayPolicies = can(PERMISSION.payrollRunRead);
  const tab = mayExempt && (!mayHours || (query.get('tab') === 'exempt' && !query.has('focus'))) ? 'exempt' : 'hours';
  const tabs = mayHours && mayExempt ? (['hours', 'exempt'] as const).map((key) => ({ key, label: t(`paySettings.policies.tab.${key}`), href: `${def.href}?tab=${key}` })) : [];
  const title = t('paySettings.menu.attendancePolicies');
  if (tab === 'exempt') return <ExemptTab head={<SettingsHead title={title} tabs={tabs} tab={tab} />} />;
  return (
    <SettingsSectionPage
      def={def}
      frame={{
        // In the head: it stays there while the settings are read, and for whoever may not read them.
        head: (actions) => (
          <>
            <SettingsHead title={title} actions={actions} tabs={tabs} tab={tab} />
            {mayPolicies ? <HourPolicies /> : null}
          </>
        ),
        parts: [
          { title: t('paySettings.policies.hours'), about: t('paySettings.policies.hoursAbout'), keys: ['payroll.overtime_day_hours', 'payroll.overtime_whole_formula'] },
          { title: t('paySettings.policies.paying'), about: t('paySettings.policies.payingAbout'), keys: ['payroll.receipt_reminder_days', 'payroll.cash_exemption_reference', 'payroll.cash_exemption_date'] },
        ],
        denied: mayPolicies ? null : undefined,
        end: <AttendanceRulesLink />,
      }}
    />
  );
}
