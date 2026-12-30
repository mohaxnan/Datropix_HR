import { Link } from '@/app/router';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { SettingsCard } from '../SettingsHead';
import { ItemsTable } from './itemsUi';
import { lineNames } from './lineNames';

/** The fixed parts of a wage. They come from the contract of each employee, so there is nothing to change here. */
export function AllowancesTab() {
  const { t } = usePayrollTranslation();
  const mayPeople = usePermissions().can(PERMISSION.employeeRead);
  return (
    <div className="flex flex-col gap-6">
      <SettingsCard id="pay-fixed" title={t('paySettings.items.fixed')} about={t('paySettings.items.fixedAbout')}>
        <ItemsTable
          label={t('paySettings.items.fixed')}
          basis
          rows={(['BASIC', 'HOUSING', 'OTHER'] as const).map((code) => ({
            key: code,
            ...lineNames(code),
            state: 'on',
            basis: t('paySettings.items.basis.CONTRACT'),
            about: t(`paySettings.items.what.${code}`),
          }))}
        />
      </SettingsCard>
      <SettingsCard id="pay-more-allowances" title={t('paySettings.items.otherAllowances')}>
        <p className="max-w-prose text-sm text-muted-foreground">{t('paySettings.items.otherAllowancesAbout')}</p>
        {mayPeople ? (
          <Link href="/people/employees" className="inline-flex items-center self-start text-sm underline underline-offset-4 hover:no-underline max-md:min-h-11">
            {t('paySettings.items.openPeople')}
          </Link>
        ) : null}
      </SettingsCard>
    </div>
  );
}
