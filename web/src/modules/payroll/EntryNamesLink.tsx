import { ExternalLinkIcon } from 'lucide-react';
import { Link } from '@/app/router';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { PAYROLL_PATHS } from './paths';
import { usePayrollTranslation } from './usePayrollTranslation';

/** From the entry form to the page of the company's names, in a new window: what was typed stays here. */
export function EntryNamesLink() {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  if (!can(PERMISSION.payrollRunManage)) return null;
  return (
    <Link
      href={PAYROLL_PATHS.names}
      target="_blank"
      rel="noopener"
      className="inline-flex items-center gap-1.5 self-start rounded-input text-sm text-primary underline-offset-4 outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring max-sm:min-h-11"
    >
      <span>
        {t('names.link')} {t('names.linkNew')}
      </span>
      <ExternalLinkIcon className="size-3.5 shrink-0" aria-hidden="true" />
    </Link>
  );
}
