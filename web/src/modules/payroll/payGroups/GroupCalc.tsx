import { Link } from '@/app/router';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { type HubCard, sectionDef } from '@/modules/settings/settingsSections';
import { mayReadSettings } from '../paySettings/items/companySettings';
import { usePayrollTranslation } from '../usePayrollTranslation';

const COMPONENTS = '/admin/settings/pay-components';

/** What a wage is made of, each with its settings page, as far as this reader may open it. A part without a page is left out; those with a choice of group open on `group`. */
export function calcLinks(can: (code: string) => boolean, mayOpen: (card: HubCard) => boolean, group: string): Array<{ key: string; href: string }> {
  const items = mayOpen('PAY_COMPONENTS');
  const on = `&group=${encodeURIComponent(group)}`;
  const loans = mayReadSettings(can, PERMISSION.loansManage);
  return [
    ...(items ? [{ key: 'allowances', href: `${COMPONENTS}?tab=allowances` }] : []),
    ...(loans ? [{ key: 'loans', href: `${COMPONENTS}?tab=loans` }] : []),
    ...(items
      ? [
          { key: 'additions', href: `${COMPONENTS}?tab=additions${on}` },
          { key: 'deductions', href: `${COMPONENTS}?tab=deductions${on}` },
        ]
      : []),
    ...(mayOpen('EOS')
      ? [
          { key: 'leave', href: `/admin/settings/eos?tab=leave${on}` },
          { key: 'eos', href: `/admin/settings/eos?tab=eos${on}` },
        ]
      : []),
  ];
}

/** The fourth part: the way to the settings of each kind of amount. The pages without a choice of group hold for all. */
export function GroupCalc({ groupId }: { groupId: string }) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  return (
    <ul className="flex flex-col gap-3.5">
      {calcLinks(can, (card) => sectionDef(card)?.readCodes.some(can) ?? false, groupId).map(({ key, href }) => (
        <li key={key} className="rounded-card border border-border bg-card px-5 py-3.5">
          <h2 className="font-semibold">{t(`paySettings.calc.${key}`)}</h2>
          <Link href={href} className="inline-flex items-center text-control underline underline-offset-4 hover:no-underline max-md:min-h-11">
            {t('paySettings.calc.open')} <span className="sr-only">{t(`paySettings.calc.${key}`)}</span>
          </Link>
        </li>
      ))}
    </ul>
  );
}
