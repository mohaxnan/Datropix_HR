import { Link, useLocationSearch } from '@/app/router';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { SettingsSectionPage } from '@/modules/settings/SettingsSectionPage';
import { EosRulesPage, GosiRatesPage } from '@/modules/settings/SettingsViewPages';
import { type SectionDef, sectionDef } from '@/modules/settings/settingsSections';
import { EntryNames } from '../EntryNamesPage';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { SettingsHead } from './SettingsHead';

// The payroll sections of the settings (`/admin/settings/…`) as pages of the payroll settings (T-0280 S1): the pages of
// before under the head, the names and the places of the approved design.

const COMPONENT_TABS = ['additions', 'deductions', 'insurance'] as const;
type ComponentTab = (typeof COMPONENT_TABS)[number];

/**
 * `/admin/settings/pay-components` — what a wage is made of: the company's own additions and deductions, and the
 * insurance rates. The address without a tab opens the rates, as it always did.
 */
export function PayComponentsPage({ def }: { def: SectionDef }) {
  const { t } = usePayrollTranslation();
  const mayNames = usePermissions().can(PERMISSION.payrollRunManage);
  const asked = new URLSearchParams(useLocationSearch()).get('tab');
  const tab: ComponentTab = (mayNames && COMPONENT_TABS.find((one) => one === asked)) || 'insurance';
  const head = (
    <SettingsHead
      title={t('paySettings.menu.components')}
      tab={tab}
      tabs={(mayNames ? COMPONENT_TABS : (['insurance'] as const)).map((key) => ({ key, label: t(`paySettings.items.tab.${key}`), href: `/admin/settings/pay-components?tab=${key}` }))}
    />
  );
  if (tab === 'insurance') {
    return (
      <>
        {head}
        <GosiRatesPage def={def} framed />
      </>
    );
  }
  return (
    <>
      {head}
      <EntryNames key={tab} kind={tab === 'additions' ? 'ADDITION' : 'DEDUCTION'} />
      {tab === 'deductions' ? <AttendanceDeductions /> : null}
    </>
  );
}

const EOS_TABS = ['eos', 'leave'] as const;

/** `/admin/settings/eos` — the end-of-service rules by version, and in the second tab the wage of leave that is paid out. */
export function EosSettingsPage({ def }: { def: SectionDef }) {
  const { t } = usePayrollTranslation();
  const tab = new URLSearchParams(useLocationSearch()).get('tab') === 'leave' ? 'leave' : 'eos';
  return (
    <>
      <SettingsHead title={t('paySettings.menu.eos')} tab={tab} tabs={EOS_TABS.map((key) => ({ key, label: t(`paySettings.calc.${key}`), href: `/admin/settings/eos?tab=${key}` }))} />
      <div className="mx-auto max-w-175">
        <EosRulesPage def={def} framed part={tab} />
      </div>
    </>
  );
}

/** The deductions that attendance brings into a wage are set with the attendance rules: the way there. */
function AttendanceDeductions() {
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

/** `/admin/settings/payroll` — the payroll settings of the company: how an hour is counted, and what paying out needs. */
export function AttendancePoliciesPage({ def }: { def: SectionDef }) {
  const { t } = usePayrollTranslation();
  return (
    <SettingsSectionPage
      def={def}
      frame={{
        head: (actions) => <SettingsHead title={t('paySettings.menu.attendancePolicies')} actions={actions} />,
        parts: [
          { title: t('paySettings.policies.hours'), about: t('paySettings.policies.hoursAbout'), keys: ['payroll.overtime_day_hours'] },
          { title: t('paySettings.policies.paying'), about: t('paySettings.policies.payingAbout'), keys: ['payroll.receipt_reminder_days', 'payroll.cash_exemption_reference', 'payroll.cash_exemption_date'] },
        ],
        end: <AttendanceDeductions />,
      }}
    />
  );
}
