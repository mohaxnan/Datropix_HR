import { useState } from 'react';
import { Link } from '@/app/router';
import { focusRingClasses } from '@/components/ui/field';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { useChainName, usePick } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import type { CompanyTaskUse } from './companyTasks';
import { useCompanyTasksWords } from './useCompanyTasksWords';

const SHORT = 2;

/** The approval paths that open the task, each leading to its request type. */
export function UsedIn({ uses, all = false }: { uses: readonly CompanyTaskUse[]; all?: boolean }) {
  const { t } = useCompanyTasksWords();
  const { can } = usePermissions();
  const pick = usePick();
  const chainName = useChainName();
  const [open, setOpen] = useState(all);
  if (uses.length === 0) return <span className="text-muted-foreground">{t('none_used')}</span>;
  // Two and one more would hide a single line behind a button of the same size.
  const shortened = !all && uses.length > SHORT + 1;
  const mayOpen = can(PERMISSION.approvalsTypeManage);
  return (
    <div className="flex flex-col items-start gap-1">
      <ul className="flex flex-col gap-1">
        {(shortened && !open ? uses.slice(0, SHORT) : uses).map((use) => {
          const text = t('used_path', { type: pick(use.request_type_name_ar, use.request_type_name_en), path: chainName(use.chain_name) });
          return (
            <li key={use.chain_id} className="wrap-anywhere">
              {mayOpen ? (
                <Link href={APPROVALS_PATHS.type(use.request_type_id, 'paths')} className="text-primary underline-offset-4 hover:underline">
                  {text}
                </Link>
              ) : (
                text
              )}
              {use.chain_active ? null : <span className="text-xs text-muted-foreground"> ({t('draft')})</span>}
            </li>
          );
        })}
      </ul>
      {shortened ? (
        <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className={cn('cursor-pointer rounded-input text-xs text-primary underline-offset-4 hover:underline max-md:min-h-11', focusRingClasses)}>
          {open ? t('used_less') : t('used_more', { count: uses.length - SHORT })}
        </button>
      ) : null}
    </div>
  );
}
